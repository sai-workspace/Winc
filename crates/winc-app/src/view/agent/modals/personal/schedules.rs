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
    if let Some(form) = &st.run_form {
        execution::draw(pane, st, form);
        return;
    }
    let head = pane.row(36.0);
    let narrow = head.w < 285.0;
    let available = head.w - if narrow || st.show_reports { 0.0 } else { 98.0 };
    let w = (available / 2.0).min(110.0);
    let bar = Rect::new(head.x, head.y, w * 2.0, 30.0);
    pane.frame
        .rect_clipped(bar, 7.0, pane.p.group_bg, pane.clip);
    for (i, label) in ["计划列表", "执行回执"].into_iter().enumerate() {
        let r = Rect::new(bar.x + i as f32 * w, bar.y, w, bar.h);
        let selected = (i == 1) == st.show_reports;
        let hover = pane.hit(r, Hit::Run(Run::Reports(i == 1)));
        if selected || hover {
            pane.frame.rect_clipped(
                r.inset(2.0, 2.0),
                5.0,
                if selected {
                    pane.p.editor_bg
                } else {
                    pane.p.hover
                },
                pane.clip,
            );
        }
        let width = pane.frame.measure(Font::ui(pane.app.fonts.ui), label);
        let gap = ((w - width) / 2.0).max(2.0);
        pane.label(
            Rect::new(r.x + gap, r.y, w - gap, r.h),
            label,
            if selected {
                pane.p.text
            } else {
                pane.p.text_muted
            },
            false,
        );
    }
    if st.show_reports {
        reports::draw(pane, st);
        return;
    }
    if narrow {
        pane.actions(&[("新建任务", Hit::Plan(Plan::New), true)]);
    } else {
        pane.button(
            Rect::new(head.right() - 88.0, head.y, 88.0, 28.0),
            "新建任务",
            Hit::Plan(Plan::New),
            true,
        );
    }
    let due = st.up_next.iter().filter(|item| st.due(item)).count();
    let watching = pane
        .app
        .agent
        .schedule_jobs
        .values()
        .filter(|job| job.watch && !job.stopping())
        .count();
    pane.caption(&format!(
        "已安排 {} 项   ·   到期 {due} 项   ·   值守中 {watching} 个 Bot",
        st.up_next.len()
    ));
    for (i, bot) in st.bots.iter().enumerate() {
        let cfg = &bot.config;
        pane.y += 8.0;
        execution::header(pane, st, i);
        let next = |id: &str| {
            if !cfg.enabled {
                return "Bot 已停用".into();
            }
            let last = st
                .reports
                .iter()
                .find(|r| r.bot == cfg.id && r.run.automation_id == id);
            let Some(item) = st
                .up_next
                .iter()
                .find(|x| x.bot_id == cfg.id && x.automation_id == id)
            else {
                return last
                    .map(|r| r.status(&st.inbox).to_owned())
                    .unwrap_or_default();
            };
            if let Some(r) = last
                && r.covers(item)
            {
                return r.status(&st.inbox).into();
            }
            let label = if st.due(item) {
                if item.catch_up_due {
                    "待补执行"
                } else {
                    "已到期"
                }
            } else {
                "下次"
            };
            format!("{label} {}", item.next_fire_at.format("%m-%d %H:%M"))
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
                if !matches!(item.schedule, ScheduleSpec::Event { .. }) {
                    cmds.push(("编辑", Hit::Plan(Plan::Edit(i, j)), false));
                }
                cmds.push(("删除", remove, false));
                pane.actions(&cmds);
            }
        }
        for (title, desc, on, action, id) in [
            (
                "只读巡检",
                format!(
                    "{}每 {} 小时",
                    if cfg.look_around.weekdays_only {
                        "工作日"
                    } else {
                        ""
                    },
                    cfg.look_around.interval_hours.max(1)
                ),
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
                &format!("{desc}   {}", if on { next(id) } else { "已暂停".into() }),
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
    pane.caption("执行周期");
    let r = pane.row(32.0);
    let w = (r.w / 4.0).min(104.0);
    for (i, (label, action, frequency)) in [
        ("每天", Plan::Weekdays(false), Frequency::Daily),
        ("工作日", Plan::Weekdays(true), Frequency::Weekdays),
        ("间隔", Plan::Interval, Frequency::Interval),
        ("单次", Plan::Once, Frequency::Once),
    ]
    .into_iter()
    .enumerate()
    {
        pane.tab(
            Rect::new(r.x + i as f32 * w, r.y, w, r.h),
            label,
            Hit::Plan(action),
            draft.frequency == frequency,
        );
    }
    pane.y += 9.0;
    let (label, hint) = match draft.frequency {
        Frequency::Interval => ("间隔分钟数（至少 5 分钟）", "60"),
        Frequency::Once => ("执行日期和时间（UTC）", "YYYY-MM-DD HH:MM"),
        _ => ("执行时间（UTC）", "09:00"),
    };
    pane.caption(label);
    let input = pane.row(32.0);
    pane.input(
        input,
        &mut draft.time,
        hint,
        Hit::Action(A::Field(Field::Time)),
        st.field == Some(Field::Time),
    );
    pane.y += 7.0;
    if draft.frequency == Frequency::Once {
        pane.wrapped(
            "到期后只执行一次。已过期的任务会在下次检查时执行。",
            pane.p.text_muted,
        );
    } else {
        let row = pane.row(53.0);
        pane.toggle(
            row,
            "错过后补执行",
            "只补执行最近一次错过的计划",
            draft.catch_up,
            Hit::Plan(Plan::CatchUp),
        );
    }
    pane.y += 8.0;
    if pane
        .app
        .agent
        .schedule_jobs
        .get(&draft.owner)
        .is_some_and(|job| job.watch && !job.stopping())
    {
        pane.wrapped(
            "此 Bot 正在值守，保存后到期任务可能立即执行。",
            pane.p.warning,
        );
    } else {
        pane.wrapped(
            "保存不会启动值守。请在计划列表中选择「本地执行」。",
            pane.p.text_muted,
        );
    }
    pane.actions(&[
        ("保存任务", Hit::Plan(Plan::Save), true),
        ("取消", Hit::Plan(Plan::Cancel), false),
    ]);
}
