//! 【Winc Agent】【自动化】编辑 Bot 档案中的计划，使用内核调度规则。

use super::*;
use winc_agent::kernel::personal::{AutomationKind, AutomationSpec, ScheduleSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanAction {
    New,
    Cancel,
    Owner(usize),
    Weekdays(bool),
    Interval,
    Once,
    CatchUp,
    Save,
    Edit(usize, usize),
    Toggle(usize, usize),
    Remove(usize, usize),
    LookAround(usize),
    Upkeep(usize),
}

#[derive(Default)]
pub(crate) struct PlanDraft {
    pub(crate) open: bool,
    pub(crate) owner: String,
    pub(crate) editing: Option<String>,
    pub(crate) title: TextField,
    pub(crate) prompt: TextField,
    pub(crate) time: TextField,
    pub(crate) frequency: Frequency,
    pub(crate) catch_up: bool,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Frequency {
    #[default]
    Daily,
    Weekdays,
    Interval,
    Once,
}

impl PlanDraft {
    /// 【Winc Agent】【周期切换】设定频率 frequency；每天和工作日共用时刻，跨格式切换时不误用另一种时间值。
    fn frequency(&mut self, frequency: Frequency) {
        if self.frequency == frequency {
            return;
        }
        match frequency {
            Frequency::Interval => self.time.set_text("60"),
            Frequency::Once => self.time.set_text(""),
            _ if matches!(self.frequency, Frequency::Once | Frequency::Interval) => {
                self.time.set_text("09:00")
            }
            _ => {}
        }
        self.frequency = frequency;
    }

    /// 【Winc Agent】【解析计划】读取当前周期和时间，返回内核触发规则或用户可修正的错误。
    fn schedule(&self) -> Result<ScheduleSpec, &'static str> {
        let raw = self.time.text().trim();
        match self.frequency {
            Frequency::Daily | Frequency::Weekdays => {
                let (hour, minute) = raw
                    .split_once(':')
                    .filter(|(h, m)| {
                        (1..=2).contains(&h.len())
                            && m.len() == 2
                            && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
                    })
                    .and_then(|(h, m)| Some((h.parse::<u8>().ok()?, m.parse::<u8>().ok()?)))
                    .filter(|&(h, m)| h < 24 && m < 60)
                    .ok_or("请填写有效时间，例如 09:30")?;
                Ok(ScheduleSpec::DailyAt {
                    hour,
                    minute,
                    weekdays_only: self.frequency == Frequency::Weekdays,
                })
            }
            Frequency::Interval => {
                let minutes = raw
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n >= 5)
                    .ok_or("间隔至少为 5 分钟，请填写整数")?;
                Ok(ScheduleSpec::IntervalMinutes { minutes })
            }
            Frequency::Once => {
                let invalid = "请填写有效的 UTC 日期与时间，例如 2027-01-15 09:30";
                let (date, time) = raw.split_once(' ').ok_or(invalid)?;
                let time = if time.len() == 5 {
                    format!("{time}:00")
                } else {
                    time.into()
                };
                let at = format!("{date}T{time}Z").parse().map_err(|_| invalid)?;
                Ok(ScheduleSpec::WakeAt { at })
            }
        }
    }
}

impl PersonalHubModalState {
    /// 【Winc Agent】【编辑任务】根据 action 新建、编辑或更新计划，无返回值。
    pub(super) fn plan_action(&mut self, action: PlanAction) {
        use PlanAction as P;
        self.status_note = None;
        match action {
            P::New | P::Edit(..) => {
                let Some(bot) = self.bots.first() else {
                    return;
                };
                let mut draft = PlanDraft {
                    open: true,
                    catch_up: true,
                    owner: bot.config.id.clone(),
                    ..Default::default()
                };
                draft.time.set_text("09:00");
                if let P::Edit(i, j) = action {
                    let Some(bot) = self.bots.get(i) else {
                        return;
                    };
                    let Some(item) = bot.config.automations.get(j) else {
                        return;
                    };
                    match &item.schedule {
                        ScheduleSpec::DailyAt {
                            hour,
                            minute,
                            weekdays_only,
                        } => {
                            draft.frequency = if *weekdays_only {
                                Frequency::Weekdays
                            } else {
                                Frequency::Daily
                            };
                            draft.time.set_text(&format!("{hour:02}:{minute:02}"));
                        }
                        ScheduleSpec::IntervalMinutes { minutes } => {
                            draft.frequency = Frequency::Interval;
                            draft.time.set_text(&minutes.to_string());
                        }
                        ScheduleSpec::WakeAt { at } => {
                            draft.frequency = Frequency::Once;
                            draft
                                .time
                                .set_text(&at.format("%Y-%m-%d %H:%M:%S%.f").to_string());
                        }
                        ScheduleSpec::Event { .. } => return,
                    }
                    draft.catch_up = item.catch_up_on_wake;
                    draft.owner = bot.config.id.clone();
                    draft.editing = Some(item.id.clone());
                    draft.title.set_text(&item.title);
                    draft.prompt.set_text(&item.prompt);
                }
                self.draft = draft;
                self.field = Some(HubField::Title);
                self.scroll = 0.0;
                self.confirm = None;
            }
            P::Owner(i) => {
                if self.draft.editing.is_none()
                    && let Some(bot) = self.bots.get(i)
                {
                    self.draft.owner = bot.config.id.clone();
                }
            }
            P::Weekdays(value) => self.draft.frequency(if value {
                Frequency::Weekdays
            } else {
                Frequency::Daily
            }),
            P::Interval => self.draft.frequency(Frequency::Interval),
            P::Once => self.draft.frequency(Frequency::Once),
            P::CatchUp => self.draft.catch_up = !self.draft.catch_up,
            P::Cancel => self.finish_plan(),
            P::Save => self.save_plan(),
            P::LookAround(i) | P::Upkeep(i) | P::Toggle(i, _) | P::Remove(i, _) => {
                let Some(mut cfg) = self.bots.get(i).map(|bot| bot.config.clone()) else {
                    return;
                };
                match action {
                    P::LookAround(_) => {
                        let task = &mut cfg.look_around;
                        task.enabled = !task.enabled;
                        if task.enabled {
                            task.enabled_at = Some(std::time::SystemTime::now().into());
                        }
                    }
                    P::Upkeep(_) => cfg.memory_upkeep.enabled = !cfg.memory_upkeep.enabled,
                    P::Toggle(_, j) => {
                        let Some(task) = cfg.automations.get_mut(j) else {
                            return;
                        };
                        task.enabled = !task.enabled;
                    }
                    P::Remove(_, j) => {
                        if j >= cfg.automations.len() {
                            return;
                        }
                        if self.confirm != Some(PersonalHit::Plan(action)) {
                            self.confirm = Some(PersonalHit::Plan(action));
                            return;
                        }
                        cfg.automations.remove(j);
                    }
                    _ => return,
                }
                self.persist(cfg);
            }
        }
    }

    /// 【Winc Agent】【编辑任务】清除草稿和焦点，回到列表，无参数和返回值。
    fn finish_plan(&mut self) {
        self.draft = PlanDraft::default();
        self.field = None;
        self.scroll = 0.0;
        self.confirm = None;
    }

    /// 【Winc Agent】【保存计划】验证当前草稿，将变更提交到所属 Bot，保留历史执行信息，无参数和返回值。
    fn save_plan(&mut self) {
        let draft = &self.draft;
        if !draft.open {
            return;
        }
        let Some(mut cfg) = self
            .bots
            .iter()
            .find(|b| b.config.id == draft.owner)
            .map(|b| b.config.clone())
        else {
            self.status_note = Some(("请选择有效的 Bot".into(), true));
            return;
        };
        let (title, prompt) = (draft.title.text().trim(), draft.prompt.text().trim());
        if title.is_empty() || prompt.is_empty() || title.chars().count() > 96 {
            self.status_note = Some(("填写任务指令和不超过 96 字的名称".into(), true));
            return;
        }
        let schedule = match draft.schedule() {
            Ok(s) => s,
            Err(message) => {
                self.status_note = Some((message.into(), true));
                return;
            }
        };
        if let Some(id) = &draft.editing {
            let Some(item) = cfg.automations.iter_mut().find(|t| &t.id == id) else {
                self.status_note = Some(("任务已变更，请刷新".into(), true));
                return;
            };
            item.schedule = schedule;
            item.catch_up_on_wake = draft.catch_up;
            item.prompt = prompt.into();
            item.title = title.into();
        } else {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            cfg.automations.push(AutomationSpec {
                id: format!("routine-{stamp}"),
                title: title.into(),
                prompt: prompt.into(),
                schedule,
                kind: AutomationKind::Routine,
                enabled: true,
                catch_up_on_wake: draft.catch_up,
                use_wake_gate: true,
                last_run_at: None,
            });
        }
        if self.persist(cfg) {
            self.finish_plan();
        }
    }
}
