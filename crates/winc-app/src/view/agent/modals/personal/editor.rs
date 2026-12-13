//! 【Winc Agent】【Bot 子页】按档案类型显示单行、多行、列表和确认操作。

use super::controls::Row;
use super::*;
use crate::app::agent::personal_panel::ProfilePage;
use crate::icons::Icon as I;
use crate::view::{AREA_LINE, draw_area_field, wrap_area_field};
use winc_agent::kernel::personal::{
    BotPermissionMode as Mode, BotRoleMode, effective_coordinator_self_deny,
};

/// 【Winc Agent】【输入项】在 pane 绘制 page 的指定字段，second 区分第二项，label 和 hint 为名称与提示，无返回值。
fn field(pane: &mut Pane<'_, '_>, page: &mut ProfilePage, second: bool, label: &str, hint: &str) {
    pane.y += 10.0;
    pane.title(label);
    let focused = page.focus == Some(second);
    let hit = Hit::Profile(Pref::Focus(second));
    let multi = page.multiline() && !second;
    let f = if second {
        &mut page.second
    } else {
        &mut page.first
    };
    if !multi {
        let r = pane.row(34.0);
        pane.input(r, f, hint, hit, focused);
        return;
    }
    let long = matches!(page.section, S::Memory | S::Soul | S::Skill);
    let h = if long {
        (pane.clip.h - 230.0).clamp(130.0, 440.0)
    } else {
        112.0
    };
    let r = pane.row(h);
    let p = pane.p;
    ui::draw_bordered_card(
        pane.frame,
        r,
        8.0,
        if focused { p.accent } else { ui::hairline(p) },
        p.editor_bg,
        pane.clip,
    );
    let area = r.inset(12.0, 9.0);
    let wrap = wrap_area_field(pane.app, pane.frame, area.w, f, focused);
    let content = wrap.lines().max(1) as f32 * AREA_LINE;
    page.max_scroll = (content - area.h).max(0.0);
    let caret = draw_area_field(pane.app, pane.frame, area, f, wrap, hint, focused);
    if focused {
        pane.app.ime.cursor = caret;
    }
    let track = Rect::new(r.right() - 8.0, area.y, 5.0, area.h);
    if let Some(thumb) = crate::layout::scrollbar_thumb(track, f.view.scroll, content) {
        pane.frame.rect_clipped(thumb, 2.5, p.scrollbar, pane.clip);
    }
    pane.hit(r, hit);
}

/// 【Winc Agent】【保存栏】在 pane 绘制针对当前页面的保存及返回操作，无返回值。
fn save(pane: &mut Pane<'_, '_>) {
    pane.y += 8.0;
    pane.actions(&[
        ("保存", Hit::Profile(Pref::Save), true),
        ("取消", Hit::Profile(Pref::Back), false),
    ]);
}

/// 【Winc Agent】【设置详情】使用 st 中索引 i 的档案绘制到 pane，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State, i: usize) {
    let bot = &st.bots[i];
    let c = &bot.config;
    let prefs = &c.preferences;
    let page = &mut st.profile;
    let toggle = |name, on, key| Row::toggle(None, name, on, Hit::Profile(Pref::Toggle(key)));
    match page.section {
        S::Identity => {
            field(pane, page, false, "显示名称", "输入名称");
            field(pane, page, true, "职责", "用一句话描述这个 Bot 的职责");
            pane.caption(&format!("Bot ID    {}", c.id));
            save(pane);
        }
        S::Model => {
            let coordinator = c.role_mode == BotRoleMode::Coordinator;
            pane.group(
                "运行方式",
                &[Row::action(
                    Some(I::Diagram),
                    "角色",
                    bot_role_label_zh(c.role_mode),
                    Hit::ToggleBotRoleMode(i),
                )
                .hint(if coordinator {
                    "点击切换为直连，由主聊天直接执行任务。"
                } else {
                    "点击切换为协调器，支持安排子任务。"
                })],
            );
            let selected = c.model.as_deref();
            let mut rows = vec![
                Row::action(
                    Some(I::Cpu),
                    "跟随内核默认",
                    "",
                    Hit::Profile(Pref::ChooseModel(None)),
                )
                .selected(selected.is_none()),
            ];
            for (index, model) in page.models.iter().enumerate() {
                rows.push(
                    Row::action(
                        None,
                        model,
                        "",
                        Hit::Profile(Pref::ChooseModel(Some(index))),
                    )
                    .selected(selected == Some(model.as_str())),
                );
            }
            pane.group("启动模型", &rows);
            if let Some(key) = selected
                && !page.models.iter().any(|m| m == key)
            {
                pane.caption(&format!("当前配置的模型不在可选列表中 · {key}"));
            }
            pane.caption("选择后自动保存，下次启动此 Bot 时生效。");
        }
        S::Computer => {
            pane.title(&format!(
                "本机   ·   {}   ·   {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
            pane.caption(&bot.dir.display().to_string());
            pane.group(
                "启动",
                &[Row::toggle(
                    Some(I::Power),
                    "随守护进程启动",
                    c.auto_start,
                    Hit::Action(A::Startup(i)),
                )],
            );
            field(pane, page, false, "并行子任务上限", "1 至 64");
            field(pane, page, true, "每天最多派发", "1 至 10000");
            save(pane);
        }
        S::Permission => {
            let rows = [
                (Mode::ReadOnly, "只读", "只允许读取与检索。"),
                (Mode::Ask, "询问", "写入文件和执行本机命令前请求确认。"),
                (
                    Mode::AcceptEdits,
                    "允许编辑",
                    "允许工作区编辑与所有者的常规 Bash 命令。",
                ),
                (
                    Mode::FullAccess,
                    "完全放行 · Full",
                    "放行常规工具，保留高风险与外部访问限制。",
                ),
            ]
            .map(|(m, name, desc)| {
                Row::action(Some(I::Shield), name, "", Hit::SetBotMode(i, m))
                    .hint(desc)
                    .selected(c.permission_mode == m)
            });
            pane.group("此 Bot 的执行权限", &rows);
            let full = Hit::SetBotMode(i, Mode::FullAccess);
            if st.confirm == Some(full) {
                pane.title("确认放行此 Bot 的常规工具？");
                pane.actions(&[
                    ("确认放行", Hit::Profile(Pref::ConfirmFull), true),
                    ("取消", Hit::Action(A::Cancel), false),
                ]);
            }
        }
        S::Projects => {
            field(
                pane,
                page,
                false,
                "授权目录",
                "每行一个绝对路径，留空取消项目绑定",
            );
            pane.caption("首个目录作为启动目录。重新启动 Bot 后切换工作目录。");
            save(pane);
            let rows: Vec<_> = page
                .projects
                .iter()
                .enumerate()
                .filter_map(|(n, path)| {
                    let label = path.to_str()?;
                    Some(
                        Row::action(
                            Some(I::Folder),
                            label,
                            "",
                            Hit::Profile(Pref::ChooseProject(n)),
                        )
                        .selected(page.first.text().lines().any(|s| s == label)),
                    )
                })
                .collect();
            pane.group("工作区 · 点击添加或移除", &rows);
        }
        S::Upkeep => {
            pane.group(
                "定时维护",
                &[
                    Row::toggle(
                        Some(I::Moon),
                        "记忆整理",
                        c.memory_upkeep.enabled,
                        Hit::Plan(Plan::Upkeep(i)),
                    ),
                    toggle(
                        "错过整理时补执行",
                        c.memory_upkeep.catch_up_on_wake,
                        Switch::CatchUp,
                    ),
                    Row::toggle(
                        Some(I::Search),
                        "只读巡检",
                        c.look_around.enabled,
                        Hit::Plan(Plan::LookAround(i)),
                    ),
                    toggle(
                        "只在工作日巡检",
                        c.look_around.weekdays_only,
                        Switch::Weekdays,
                    ),
                ],
            );
            field(pane, page, false, "每天整理时间（UTC 整点）", "0 至 23");
            field(pane, page, true, "巡检间隔（小时）", "1 至 255");
            save(pane);
        }
        S::Inactivity => {
            let rows = [
                (1, "1 天"),
                (3, "3 天"),
                (5, "5 天"),
                (7, "7 天"),
                (14, "14 天"),
                (30, "30 天"),
                (0, "关闭"),
            ]
            .map(|(n, label)| {
                Row::action(None, label, "", Hit::Profile(Pref::Days(n)))
                    .selected(prefs.inactive_days == n)
            });
            pane.group("超过所选时间未更新的未完成事项会在概览中标记", &rows);
        }
        S::Soul | S::Memory | S::Skill => {
            let skill = page.selected_skill.clone();
            if page.section == S::Skill && skill.is_none() {
                field(
                    pane,
                    page,
                    true,
                    "技能名称",
                    "字母、数字、汉字、连字符或下划线",
                );
            }
            let (name, max) = match page.section {
                S::Soul => ("灵魂 · 行为与职责", 8000),
                S::Memory => ("长期记忆", 12000),
                _ => (skill.as_deref().unwrap_or("技能内容"), 6000),
            };
            field(pane, page, false, name, "输入 Markdown 正文");
            pane.caption(&format!(
                "{} / {max} 字    ·    Ctrl / Cmd + S 保存",
                page.first.text().chars().count()
            ));
            save(pane);
            if page.section == S::Memory && page.backups > 0 {
                let undo = Hit::UndoBotMemory(i);
                if st.confirm == Some(undo) {
                    pane.caption("将使用最近备份替换当前记忆，并丢弃未保存内容。");
                    pane.actions(&[
                        ("确认恢复", undo, true),
                        ("取消", Hit::Action(A::Cancel), false),
                    ]);
                } else {
                    pane.actions(&[("恢复上一份记忆", Hit::Action(A::ConfirmMemory(i)), false)]);
                }
            }
        }
        S::Connectors => {
            pane.group(
                "微信",
                &[
                    toggle("允许微信消息", prefs.wechat_enabled, Switch::Wechat)
                        .hint("仅控制此 Bot 的接收权限。"),
                    Row::toggle(
                        None,
                        "启动时自动接入",
                        c.auto_connect_im,
                        Hit::Action(A::Connect(i)),
                    )
                    .hint("使用已登录的微信账号。"),
                    Row::link(
                        I::Users,
                        "谁可以提问",
                        format!("{} 位访客", c.who_can_ask.len()),
                        S::Ask,
                    ),
                ],
            );
            pane.caption("账号登录由网关的微信面板管理。此处不会更换账号。");
        }
        S::Ask => {
            field(
                pane,
                page,
                false,
                "允许提问的外部用户 ID",
                "每行一位用户，清空后仅允许所有者",
            );
            pane.caption("只授权提问，不授予审批、管理或所有者权限。");
            if prefs.sharing_paused {
                pane.caption("分享已暂停。名单保存后需在分享页开启。")
            } else {
                pane.caption("保存后名单立即生效。请只添加可信用户。")
            }
            save(pane);
        }
        S::Share => {
            let count = c.who_can_ask.len();
            pane.group(
                "通过已连接的渠道分享",
                &[
                    toggle(
                        "允许名单中的用户提问",
                        count > 0 && !prefs.sharing_paused,
                        Switch::Sharing,
                    ),
                    Row::link(I::Users, "管理提问名单", format!("{count} 人"), S::Ask),
                ],
            );
            pane.caption("访客与所有者共用同一个 Bot 上下文。关闭分享会保留名单。");
            pane.caption("不会生成公开链接，也不会发送邀请。");
        }
        S::Tools => {
            let active = c.role_mode == BotRoleMode::Coordinator;
            pane.group(
                "主会话工具",
                &[Row::action(
                    Some(I::Diagram),
                    "角色",
                    bot_role_label_zh(c.role_mode),
                    Hit::ToggleBotRoleMode(i),
                )],
            );
            if active {
                let current = effective_coordinator_self_deny(c);
                pane.title("当前禁用");
                pane.caption(&current.join("、"));
                let preview = page.tool_preview(c);
                let rows = [
                    ("bash", "Bash 命令"),
                    ("read", "读取文件"),
                    ("write", "写入文件"),
                    ("edit", "编辑文件"),
                    ("apply_patch", "应用补丁"),
                ]
                .map(|(id, name)| {
                    Row::toggle(
                        None,
                        name,
                        preview.iter().any(|tool| tool == id),
                        Hit::Profile(Pref::Tool(id)),
                    )
                });
                pane.group("禁用工具 · 保存后生效", &rows);
                field(
                    pane,
                    page,
                    false,
                    "自定义禁用名单",
                    "多个工具用逗号分隔，留空使用默认限制",
                );
                pane.caption("名单替代协调器默认限制，基础权限和子任务不变。");
                pane.y += 8.0;
                pane.actions(&[
                    ("保存", Hit::Profile(Pref::Save), true),
                    ("恢复默认", Hit::Profile(Pref::DefaultTools), false),
                    ("取消", Hit::Profile(Pref::Back), false),
                ]);
            } else {
                pane.caption("直连模式遵循 Bot 权限，不使用协调器的禁用名单。");
            }
        }
        S::Skills => {
            pane.y += 6.0;
            pane.actions(&[("新建专属技能", Hit::Profile(Pref::NewSkill), true)]);
            let rows: Vec<_> = page
                .skills
                .iter()
                .enumerate()
                .map(|(n, name)| {
                    Row::action(Some(I::FileText), name, "", Hit::Profile(Pref::Skill(n)))
                })
                .collect();
            if rows.is_empty() {
                pane.caption("尚无专属技能。保存后仅在此 Bot 中使用。")
            } else {
                pane.group("专属技能", &rows)
            }
        }
        S::Archive => {
            pane.title(&format!("归档 {} · {}", c.name, c.id));
            pane.caption(
                "归档将停用此 Bot 并从联系人中移除。档案、聊天记录和记忆保留在 bots/.archive。",
            );
            if st.runtime_pending() {
                pane.caption("正在核对运行状态…");
                return;
            }
            if st
                .runtime_by_bot
                .get(&c.id)
                .is_some_and(|runtime| runtime.online)
            {
                pane.caption("此 Bot 正在运行，请先停止再归档。");
                pane.actions(&[
                    ("停止运行", Hit::ToggleBotOnline(i), false),
                    ("取消", Hit::Profile(Pref::Back), false),
                ]);
                return;
            }
            pane.actions(&[
                ("确认归档", Hit::Profile(Pref::Archive), false),
                ("取消", Hit::Profile(Pref::Back), false),
            ]);
        }
        S::Home => {}
    }
}
