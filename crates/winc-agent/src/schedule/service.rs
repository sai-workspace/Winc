//! 【Winc Agent】【计划监控】连接常驻后端监控后台值守任务，连接中断时仅查询重连，不因客户端退出停止任务。

use super::{Channel, ScheduleEvent};
use anyhow::Result;
use sai_core::kernel::personal::{BotConfig, BotRuntimeScheduler};
use sai_protocol::{
    Launch,
    schedules::{ScheduleJobSnapshot, ScheduleRequest, ScheduleResponse, ScheduleState},
};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

/// 【Winc Agent】【失败投递】传入通道、调度器和错误文本，脱敏后发送 Failed 事件。
fn fail(channel: &Channel, scheduler: &BotRuntimeScheduler, message: &str) {
    let message = scheduler.secrets.redact_output(message);
    let _ = channel.send(ScheduleEvent::Failed(message));
}

/// 【Winc Agent】【监控循环】传入已确认的配置和目录，提交或挂接后台任务并持续投射事件和终态。
#[allow(clippy::too_many_arguments)]
pub(super) async fn monitor(
    scheduler: BotRuntimeScheduler,
    bot: String,
    config: Option<BotConfig>,
    bin: PathBuf,
    cwd: PathBuf,
    watch: bool,
    launch: Option<Launch>,
    attach: Option<ScheduleJobSnapshot>,
    stop_rx: Receiver<()>,
    channel: &Channel,
) -> Result<()> {
    let mut client: Option<sai_client::Client> = None;
    let mut job = attach;
    let mut bound_job_id = job.as_ref().map(|snapshot| snapshot.job_id.clone());
    let mut last_receipts = 0_u64;
    if let Some(snapshot) = &job {
        last_receipts = snapshot.receipts_revision;
        if !channel.send(ScheduleEvent::Checked(snapshot.receipts.clone())) {
            return Ok(());
        }
    }
    let mut stop_requested = false;
    let mut stop_sent = false;
    let mut failures = 0_u32;
    loop {
        // 1. 【Winc Agent】【本地退出】显式停止才请求服务端停止；事件接收端消失时保留后台值守
        match stop_rx.try_recv() {
            Ok(()) => stop_requested = true,
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) if !stop_requested => return Ok(()),
            Err(TryRecvError::Disconnected) => {}
        }
        // 2. 【Winc Agent】【连接服务】已提交或挂接的任务只发现既有服务，绝不重新启动已手动停止的服务
        if client.is_none() {
            let connected = if job.is_some() {
                sai_client::Client::discover().await
            } else {
                match sai_client::Client::discover().await {
                    Ok(found) => Ok(found),
                    Err(_) => sai_client::Client::ensure(&bin, &cwd).await,
                }
            };
            match connected {
                Ok(found) => client = Some(found),
                Err(error) => {
                    failures = failures.saturating_add(1);
                    if failures >= 10 {
                        fail(
                            channel,
                            &scheduler,
                            &format!("无法连接后台计划服务：{error}"),
                        );
                        return Ok(());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    continue;
                }
            }
            // 3. 【Winc Agent】【重连查询】已有任务时只按 Bot 核对同一代次，不把新代次当成原任务
            if job.is_some() {
                let Some(bound) = bound_job_id.clone() else {
                    fail(channel, &scheduler, "缺少后台任务代次，请重新查询状态");
                    return Ok(());
                };
                let response = client
                    .as_mut()
                    .expect("客户端已连接")
                    .schedule(ScheduleRequest::Status { bot: bot.clone() })
                    .await;
                match response {
                    Ok(ScheduleResponse::Snapshot { job: Some(latest) })
                        if latest.job_id == bound =>
                    {
                        job = Some(latest);
                    }
                    Ok(ScheduleResponse::Snapshot { job: Some(_) })
                    | Ok(ScheduleResponse::Snapshot { job: None }) => {
                        fail(
                            channel,
                            &scheduler,
                            "后台计划任务已变化或不存在，请重新查询状态核对",
                        );
                        return Ok(());
                    }
                    Ok(_) | Err(_) => {
                        client = None;
                        failures = failures.saturating_add(1);
                        if failures >= 10 {
                            fail(
                                channel,
                                &scheduler,
                                "与后台计划服务的连接中断，请重新查询状态核对",
                            );
                            return Ok(());
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                }
            }
        }
        // 4. 【Winc Agent】【首次启动】只有显式请求才提交 Start，失败不自动重发
        if job.is_none() {
            let (Some(config), Some(launch)) = (config.as_ref(), launch.as_ref()) else {
                fail(channel, &scheduler, "后台任务已不存在，请重新查询状态核对");
                return Ok(());
            };
            let response = client
                .as_mut()
                .expect("客户端已连接")
                .schedule(ScheduleRequest::Start {
                    bot: bot.clone(),
                    config: config.clone(),
                    cwd: cwd.clone(),
                    watch,
                    launch: launch.clone(),
                })
                .await;
            match response {
                Ok(ScheduleResponse::Snapshot { job: Some(started) }) => {
                    bound_job_id = Some(started.job_id.clone());
                    job = Some(started);
                    continue;
                }
                Ok(ScheduleResponse::Snapshot { job: None }) => {
                    fail(channel, &scheduler, "后台服务未返回计划任务状态");
                    return Ok(());
                }
                Ok(_) => {
                    fail(channel, &scheduler, "后台服务返回了意外的启动响应");
                    return Ok(());
                }
                Err(error) => {
                    fail(
                        channel,
                        &scheduler,
                        &format!("启动请求结果未知，请查询后台任务状态核对，不会自动重发：{error}"),
                    );
                    return Ok(());
                }
            }
        }
        let bound = bound_job_id
            .clone()
            .expect("已提交或挂接的任务必须绑定代次");
        let snapshot = job.as_mut().expect("任务快照已存在");
        // 5. 【Winc Agent】【安全停止】停止按任务代次绑定，发送前标记已尝试，断线后不重发
        if stop_requested && !stop_sent {
            stop_sent = true;
            let response = client
                .as_mut()
                .expect("客户端已连接")
                .schedule(ScheduleRequest::Stop {
                    bot: bot.clone(),
                    job_id: Some(bound.clone()),
                })
                .await;
            match response {
                Ok(ScheduleResponse::Snapshot { job: Some(updated) })
                    if updated.job_id == bound =>
                {
                    *snapshot = updated;
                }
                Ok(ScheduleResponse::Snapshot { job: Some(_) }) => {
                    fail(
                        channel,
                        &scheduler,
                        "后台计划任务代次已变化，停止请求未作用于其他任务，请核对状态",
                    );
                    return Ok(());
                }
                Ok(ScheduleResponse::Snapshot { job: None }) => {
                    fail(
                        channel,
                        &scheduler,
                        "后台计划任务已变化或不存在，停止请求未作用于其他任务，请核对状态",
                    );
                    return Ok(());
                }
                Ok(_) => {
                    fail(channel, &scheduler, "后台服务返回了意外的停止响应");
                    return Ok(());
                }
                Err(error) => {
                    fail(
                        channel,
                        &scheduler,
                        &format!("停止请求结果未知，请核对后台任务状态，不会自动重发：{error}"),
                    );
                    return Ok(());
                }
            }
        }
        // 6. 【Winc Agent】【投射事件】只在新回执批次时发送 Checked，终态发送 Stopped 或 Failed
        if snapshot.receipts_revision != last_receipts {
            last_receipts = snapshot.receipts_revision;
            if !channel.send(ScheduleEvent::Checked(snapshot.receipts.clone())) {
                return Ok(());
            }
        }
        if snapshot.is_terminal() {
            if snapshot.state == ScheduleState::Failed {
                let message = snapshot
                    .error
                    .clone()
                    .unwrap_or_else(|| "后台计划执行失败".into());
                fail(channel, &scheduler, &message);
            } else {
                let _ = channel.send(ScheduleEvent::Stopped);
            }
            return Ok(());
        }
        // 7. 【Winc Agent】【等待变化】按代次等待版本变化，断线重连不会把其他代次当作原任务
        let revision = snapshot.revision;
        let response = client
            .as_mut()
            .expect("客户端已连接")
            .schedule(ScheduleRequest::Wait {
                bot: bot.clone(),
                revision,
                timeout_ms: 500,
                job_id: Some(bound.clone()),
            })
            .await;
        match response {
            Ok(ScheduleResponse::Snapshot { job: Some(next) }) if next.job_id == bound => {
                *snapshot = next;
                failures = 0;
            }
            Ok(ScheduleResponse::Snapshot { job: Some(_) })
            | Ok(ScheduleResponse::Snapshot { job: None }) => {
                fail(
                    channel,
                    &scheduler,
                    "后台计划任务已变化或不存在，请重新查询状态核对",
                );
                return Ok(());
            }
            Ok(_) => {
                fail(channel, &scheduler, "后台服务返回了意外的等待响应");
                return Ok(());
            }
            Err(_) => {
                client = None;
                failures = failures.saturating_add(1);
                if failures >= 10 {
                    fail(
                        channel,
                        &scheduler,
                        "与后台计划服务的连接中断，请重新查询状态核对",
                    );
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
    }
}
