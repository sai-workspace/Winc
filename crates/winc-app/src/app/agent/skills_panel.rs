//! 【Winc Agent】【`/skills` 技能暴露策略 GUI 配置状态与热重载】
//! 专职负责读取 `models.json` 的 `skills` 策略与当前工作区/内置技能清单，支持：
//! 1. 内置技能与外部技能的 4 态默认暴露面切换（`索引 / 仅名 / Jev / 隐藏`）；
//! 2. 按来源筛选（全部 / 内置 / 外部）与关键词搜索；
//! 3. 单技能细粒度暴露面覆盖与单项/全量恢复默认；
//! 4. 实时持久化至 `models.json` 并通过 `__reload_skills__` 原地热重载内置内核。

use std::path::{Path, PathBuf};

use winc_agent::acp::AcpCommand;
use winc_agent::completion::{SkillEntry, discover_kernel_skills};
use winc_agent::kernel::config_store::{read_models_file, save_skill_policy};
use winc_agent::kernel::tools::skill_policy::{
    SkillExposure, SkillExposureCounts, SkillPolicyConfig,
};
use winc_agent::paths::kernel_models_path;

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `/skills` 面板来源筛选维度（`0=全部`、`1=仅内置`、`2=仅外部`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkillsSourceFilter {
    All,
    Builtin,
    External,
}

impl SkillsSourceFilter {
    /// 从交互槽位下标解析来源筛选维度。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::Builtin,
            2 => Self::External,
            _ => Self::All,
        }
    }

    /// 转换为交互槽位下标。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::All => 0,
            Self::Builtin => 1,
            Self::External => 2,
        }
    }
}

/// 四个技能暴露档位按展示顺序排列的常量数组。
pub(crate) const SKILL_EXPOSURE_OPTIONS: [SkillExposure; 4] = [
    SkillExposure::Index,
    SkillExposure::NameOnly,
    SkillExposure::JevRoute,
    SkillExposure::Hidden,
];

/// 从 0..=3 槽位下标解析对应的 `SkillExposure`。
pub(crate) const fn skill_exposure_from_slot(slot: u8) -> SkillExposure {
    match slot {
        1 => SkillExposure::NameOnly,
        2 => SkillExposure::JevRoute,
        3 => SkillExposure::Hidden,
        _ => SkillExposure::Index,
    }
}

/// `/skills` 配置面板交互状态。
pub(crate) struct SkillsModalState {
    pub(crate) policy: SkillPolicyConfig,
    pub(crate) skills: Vec<SkillEntry>,
    pub(crate) filter: TextField,
    pub(crate) source_filter: SkillsSourceFilter,
    pub(crate) jev_routing_enabled: bool,
    pub(crate) scroll: f32,
    pub(crate) status_note: Option<(String, bool)>,
    pub(crate) models_path: PathBuf,
}

impl SkillsModalState {
    /// 返回当前已发现技能按 4 态暴露面分布的统计计数。
    pub(crate) fn counts(&self) -> SkillExposureCounts {
        self.policy
            .summarize_counts(&self.skills, self.jev_routing_enabled)
    }

    /// 计算当前来源筛选 + 搜索关键词匹配到的技能下标列表（内置在前、按名称有序）。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        let q = self.filter.text().trim().to_ascii_lowercase();
        self.skills
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                let src_ok = match self.source_filter {
                    SkillsSourceFilter::All => true,
                    SkillsSourceFilter::Builtin => entry.is_sai_builtin(),
                    SkillsSourceFilter::External => !entry.is_sai_builtin(),
                };
                if !src_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                entry.name.to_ascii_lowercase().contains(&q)
                    || entry.description.to_ascii_lowercase().contains(&q)
                    || entry.source_tag().to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, _)| idx)
            .collect()
    }
}

impl App {
    /// 打开 `/skills` 技能暴露策略配置面板（读取默认 `models.json` 与当前工作区技能）。
    pub(crate) fn open_agent_skills_modal(&mut self) {
        let Some(models_path) = kernel_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_skills_modal_with_path(models_path);
    }

    /// 使用指定 `models.json` 路径打开 `/skills` 配置面板（供常规入口与离线回归测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 配置文件路径
    pub(crate) fn open_agent_skills_modal_with_path(&mut self, models_path: PathBuf) {
        let cwd = self.agent_cwd();
        let doc = read_models_file(&models_path).unwrap_or_default();
        let policy = doc.skills.unwrap_or_default();
        let jev_routing_enabled = doc.jev.as_ref().is_some_and(|j| j.routing.enabled);
        let mut skills = discover_kernel_skills(&cwd);
        skills.sort_by(|a, b| {
            b.is_sai_builtin()
                .cmp(&a.is_sai_builtin())
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        self.agent.modal = Some(AgentModal::Skills(SkillsModalState {
            policy,
            skills,
            filter: TextField::default(),
            source_filter: SkillsSourceFilter::All,
            jev_routing_enabled,
            scroll: 0.0,
            status_note: None,
            models_path,
        }));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 设置内置或外部来源的默认暴露档位，并即时持久化与热重载内核。
    ///
    /// 参数:
    /// - `builtin`: `true` 对应内置技能默认档，`false` 对应外部技能默认档
    /// - `exposure`: 目标暴露档位
    pub(crate) fn skills_modal_set_source_default(&mut self, builtin: bool, exposure: SkillExposure) {
        let save_req = if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            let next_val = if exposure == SkillExposure::Index {
                None
            } else {
                Some(exposure)
            };
            st.policy.set_source_default(builtin, next_val);
            Some((st.models_path.clone(), st.policy.clone()))
        } else {
            None
        };
        if let Some((path, policy)) = save_req {
            let scope = if builtin { "内置技能" } else { "外部技能" };
            self.persist_and_reload_skills_modal(
                &path,
                &policy,
                format!("{scope}默认暴露档已设为「{}」并热重载", exposure.label_zh()),
            );
        }
    }

    /// 切换来源筛选标签（全部 / 内置 / 外部）。
    pub(crate) fn skills_modal_set_source_filter(&mut self, slot: u8) {
        if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            st.source_filter = SkillsSourceFilter::from_slot(slot);
            st.scroll = 0.0;
            self.request_redraw();
        }
    }

    /// 为指定技能下标设置单技能暴露档位，并即时持久化与热重载内核。
    ///
    /// 参数:
    /// - `skill_idx`: `SkillsModalState::skills` 中的原始下标
    /// - `exposure`: 目标暴露档位
    pub(crate) fn skills_modal_set_skill_exposure(&mut self, skill_idx: usize, exposure: SkillExposure) {
        let save_req = if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            let Some(entry) = st.skills.get(skill_idx) else {
                return;
            };
            let name = entry.name.clone();
            st.policy.set_skill_override(&name, exposure);
            Some((st.models_path.clone(), st.policy.clone(), name))
        } else {
            None
        };
        if let Some((path, policy, name)) = save_req {
            self.persist_and_reload_skills_modal(
                &path,
                &policy,
                format!("已将 {name} 设为「{}」并热重载", exposure.label_zh()),
            );
        }
    }

    /// 清除指定技能的显式覆盖规则，恢复跟随其来源默认档位。
    pub(crate) fn skills_modal_reset_skill(&mut self, skill_idx: usize) {
        let save_req = if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            let Some(entry) = st.skills.get(skill_idx) else {
                return;
            };
            let name = entry.name.clone();
            if !st.policy.clear_skill_override(&name) {
                return;
            }
            Some((st.models_path.clone(), st.policy.clone(), name))
        } else {
            None
        };
        if let Some((path, policy, name)) = save_req {
            self.persist_and_reload_skills_modal(
                &path,
                &policy,
                format!("已恢复 {name} 跟随来源默认策略"),
            );
        }
    }

    /// 重置全部技能暴露策略为默认空配置（所有技能恢复 `索引` 暴露）。
    pub(crate) fn skills_modal_reset_all(&mut self) {
        let save_req = if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            st.policy = SkillPolicyConfig::default();
            Some((st.models_path.clone(), st.policy.clone()))
        } else {
            None
        };
        if let Some((path, policy)) = save_req {
            self.persist_and_reload_skills_modal(
                &path,
                &policy,
                "已恢复全部技能为默认「索引」策略并热重载".to_owned(),
            );
        }
    }

    /// 重新扫描磁盘技能目录并重新读取 `models.json`。
    pub(crate) fn skills_modal_reload(&mut self) {
        let path = match &self.agent.modal {
            Some(AgentModal::Skills(st)) => st.models_path.clone(),
            _ => return,
        };
        self.agent.completion.invalidate();
        self.open_agent_skills_modal_with_path(path);
        if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
            st.status_note = Some(("已重新扫描工作区与内置技能列表".to_owned(), false));
        }
        self.notify_kernel_reload("__reload_skills__");
        self.request_redraw();
    }

    /// 将 `SkillPolicyConfig` 写入磁盘并向内置内核下发原地热重载通知。
    fn persist_and_reload_skills_modal(
        &mut self,
        path: &Path,
        policy: &SkillPolicyConfig,
        ok_msg: String,
    ) {
        match save_skill_policy(path, policy) {
            Ok(()) => {
                self.agent.completion.invalidate();
                self.notify_kernel_reload("__reload_skills__");
                if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
                    st.status_note = Some((ok_msg.clone(), false));
                }
                self.agent.push_toast(ok_msg, false);
            }
            Err(err) => {
                let msg = format!("保存技能策略失败：{err}");
                if let Some(AgentModal::Skills(st)) = &mut self.agent.modal {
                    st.status_note = Some((msg.clone(), true));
                }
                self.agent.push_toast(msg, true);
            }
        }
        self.request_redraw();
    }

    /// 向当前活跃内置内核会话发送静默配置热重载指令（如 `__reload_skills__` / `__reload_jev__`）。
    pub(crate) fn notify_kernel_reload(&self, config_id: &str) {
        if self.active_agent_is_builtin()
            && let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
        {
            let _ = host.send_to(
                "builtin",
                AcpCommand::SetConfigOption {
                    session_id: sid,
                    config_id: config_id.to_owned(),
                    value: String::new(),
                },
            );
        }
    }

    /// 处理 `/skills` 配置面板内的全部点击事件。
    pub(crate) fn handle_agent_skills_hit(&mut self, hit: super::AgentHit, x: f32, y: f32) {
        match hit {
            super::AgentHit::SkillsSearchField => {
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            super::AgentHit::SkillsSourceFilter(slot) => self.skills_modal_set_source_filter(slot),
            super::AgentHit::SkillsDefaultExposure(builtin, slot) => {
                self.skills_modal_set_source_default(builtin, skill_exposure_from_slot(slot));
            }
            super::AgentHit::SkillsItemExposure(idx, slot) => {
                self.skills_modal_set_skill_exposure(idx, skill_exposure_from_slot(slot));
            }
            super::AgentHit::SkillsItemReset(idx) => self.skills_modal_reset_skill(idx),
            super::AgentHit::SkillsResetAll => self.skills_modal_reset_all(),
            super::AgentHit::SkillsReload => self.skills_modal_reload(),
            _ => {}
        }
    }
}
