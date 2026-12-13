//! 【Winc Agent】【自动化】例行任务、只读巡检和记忆整理。
use super::*;
use winc_agent::kernel::personal::ScheduleSpec;

/// 【Winc Agent】【计划列表】在 pane 内按 st 的 Bot 分组显示计划、下次执行时间与状态，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    if st.bots.is_empty() {
        pane.title("先选择一个执行任务的 Bot");
        pane.caption("创建 Bot 后，可以设置每日任务、只读巡检和记忆整理。");
        pane.actions(&[("创建 Bot", Hit::SelectTab(0), true)]);
        return;
    }
    if st.draft.open {
        edit(pane, st);
        return;
    }
    let head = pane.row(32.0);
    pane.label(
        Rect::new(head.x, head.y, head.w - 96.0, head.h),
        &format!("{} 项已安排   ·   UTC", st.up_next.len()),
        pane.p.text,
        false,
    );
    pane.button(
        Rect::new(head.right() - 92.0, head.y, 92.0, 28.0),
        "新建任务",
        Hit::Plan(Plan::New),
        true,
    );
    if !st.daemon_online && !st.runtime_pending() {
        pane.caption("守护进程未连接。启动后才能执行本机计划。");
    }
    for (i, bot) in st.bots.iter().enumerate() {
        let cfg = &bot.config;
        pane.y += 8.0;
        pane.title(&format!(
            "{}   ·   {}",
            cfg.name,
            if cfg.enabled {
                "已启用"
            } else {
                "Bot 已停用"
            }
        ));
        let next = |id: &str| {
            st.up_next
                .iter()
                .find(|x| x.bot_id == cfg.id && x.automation_id == id)
                .map(|s| {
                    if s.catch_up_due {
                        "等待补执行".to_string()
                    } else {
                        format!("下次 {}", s.next_fire_at.format("%m-%d %H:%M"))
                    }
                })
                .unwrap_or_default()
        };
        for (j, item) in cfg.automations.iter().enumerate() {
            pane.divider();
            pane.y += 5.0;
            pane.title(&item.title);
            let desc = match &item.schedule {
                ScheduleSpec::DailyAt {
                    hour,
                    minute,
                    weekdays_only,
                } => format!(
                    "{} {hour:02}:{minute:02}",
                    if *weekdays_only {
                        "工作日"
                    } else {
                        "每天"
                    }
                ),
                ScheduleSpec::IntervalMinutes { minutes } => format!("每 {minutes} 分钟"),
                ScheduleSpec::Event { source, .. } => format!("事件 {source}"),
                ScheduleSpec::WakeAt { at } => format!("单次 {}", at.format("%m-%d %H:%M")),
            };
            pane.caption(&format!(
                "{}   ·   {}",
                desc,
                if item.enabled {
                    next(&item.id)
                } else {
                    "已暂停".into()
                }
            ));
            pane.caption(&item.prompt);
            let remove = Hit::Plan(Plan::Remove(i, j));
            if st.confirm == Some(remove) {
                pane.actions(&[
                    ("确认删除", remove, true),
                    ("取消", Hit::Plan(Plan::Cancel), false),
                ]);
            } else {
                let mut cmds = vec![(
                    if item.enabled { "暂停" } else { "恢复" },
                    Hit::Plan(Plan::Toggle(i, j)),
                    false,
                )];
                if matches!(item.schedule, ScheduleSpec::DailyAt { .. }) {
                    cmds.push(("编辑", Hit::Plan(Plan::Edit(i, j)), false));
                }
                cmds.push(("删除", remove, false));
                pane.actions(&cmds);
            }
        }
        for (title, desc, on, action, id) in [
            (
                "只读巡检",
                format!("每 {} 小时", cfg.look_around.interval_hours),
                cfg.look_around.enabled,
                Plan::LookAround(i),
                "__look_around__",
            ),
            (
                "记忆整理",
                format!("每天 {:02}:00", cfg.memory_upkeep.hour_utc),
                cfg.memory_upkeep.enabled,
                Plan::Upkeep(i),
                "__memory_upkeep__",
            ),
        ] {
            pane.divider();
            let row = pane.row(60.0);
            let line = Rect::new(row.x, row.y + 7.0, row.w - 80.0, 23.0);
            pane.label(line, title, pane.p.text, false);
            pane.label(
                Rect::new(line.x, line.bottom(), line.w, 20.0),
                &format!("{desc}   {}", next(id)),
                pane.p.text_muted,
                true,
            );
            pane.button(
                Rect::new(row.right() - 68.0, row.y + 16.0, 68.0, 26.0),
                if on { "暂停" } else { "启用" },
                Hit::Plan(action),
                false,
            );
        }
        pane.end();
    }
}

/// 【Winc Agent】【计划编辑】在 pane 显示 st 当前任务表单，支持键盘切换输入框，无返回值。
fn edit(pane: &mut Pane<'_, '_>, st: &mut State) {
    let draft = &mut st.draft;
    pane.title(if draft.editing.is_some() {
        "编辑任务"
    } else {
        "新建任务"
    });
    pane.caption("执行 Bot");
    let choices: Vec<_> = st
        .bots
        .iter()
        .enumerate()
        .filter(|(_, b)| draft.editing.is_none() || b.config.id == draft.owner)
        .map(|(i, b)| {
            (
                b.config.name.as_str(),
                Hit::Plan(Plan::Owner(i)),
                b.config.id == draft.owner,
            )
        })
        .collect();
    pane.actions(&choices);
    for (label, kind, f, hint) in [
        (
            "任务名称",
            Field::Title,
            &mut draft.title,
            "例如  每日项目摘要",
        ),
        (
            "任务指令",
            Field::Prompt,
            &mut draft.prompt,
            "描述要执行的操作和预期结果",
        ),
        ("执行时间（UTC）", Field::Time, &mut draft.time, "09:00"),
    ] {
        pane.y += 7.0;
        pane.caption(label);
        let input = pane.row(32.0);
        pane.input(
            input,
            f,
            hint,
            Hit::Action(A::Field(kind)),
            st.field == Some(kind),
        );
    }
    pane.y += 8.0;
    pane.caption("重复周期");
    let r = pane.row(32.0);
    let w = (r.w / 2.0).min(114.0);
    for (i, label) in ["每天", "仅工作日"].into_iter().enumerate() {
        pane.tab(
            Rect::new(r.x + i as f32 * w, r.y, w, r.h),
            label,
            Hit::Plan(Plan::Weekdays(i == 1)),
            draft.weekdays == (i == 1),
        );
    }
    pane.y += 12.0;
    if draft.editing.is_none() {
        pane.caption("保存后启用。错过当天的执行时间时，守护进程会补执行一次。");
    }
    pane.actions(&[
        ("保存任务", Hit::Plan(Plan::Save), true),
        ("取消", Hit::Plan(Plan::Cancel), false),
    ]);
}
