//! 【Winc Agent】【权限切换】只使用目标会话握手时声明的模式和配置接口。

use super::{App, commands::resolve_compatible_mode};
use winc_agent::acp::{AcpCommand, ConfigOption, ModeInfo};

/// 【Winc Agent】【权限声明】从会话配置 options 中返回权限选择项。
fn mode_option(options: &[ConfigOption]) -> Option<&ConfigOption> {
    options
        .iter()
        .find(|c| c.id == "mode" || c.category == "mode")
}

/// 【Winc Agent】【权限回显】用 options 中的权限更新 current，其他配置变动保留原值，无返回值。
pub(super) fn sync_current(options: &[ConfigOption], current: &mut String) {
    if let Some(opt) = mode_option(options) {
        current.clone_from(&opt.current_value);
    }
}

/// 【Winc Agent】【权限菜单】按配置 options 优先、旧协议 legacy 备用的顺序返回可选模式。
pub(super) fn choices(options: &[ConfigOption], legacy: &[ModeInfo]) -> Vec<ModeInfo> {
    match mode_option(options) {
        Some(opt) => opt
            .options
            .iter()
            .map(|c| ModeInfo {
                id: c.value.clone(),
                name: if c.name.is_empty() {
                    c.value.clone()
                } else {
                    c.name.clone()
                },
                description: c.description.clone(),
            })
            .collect(),
        None => legacy.to_vec(),
    }
}

/// 【Winc Agent】【权限下发】根据 sid 的配置 options 与旧模式 legacy 校验输入 desired，返回后端原值和指令。
fn command(
    sid: &str,
    options: &[ConfigOption],
    legacy: &[ModeInfo],
    desired: &str,
) -> Option<(String, AcpCommand)> {
    let id = resolve_compatible_mode(&choices(options, legacy), desired)?;
    let cmd = match mode_option(options) {
        Some(opt) => AcpCommand::SetConfigOption {
            session_id: sid.to_owned(),
            config_id: opt.id.clone(),
            value: id.clone(),
        },
        None => AcpCommand::SetMode {
            session_id: sid.to_owned(),
            mode_id: id.clone(),
        },
    };
    Some((id, cmd))
}

impl App {
    /// 【Winc Agent】【权限路由】按 backend 与 sid 返回对应标签的配置和模式声明。
    fn session_modes(&self, backend: &str, sid: &str) -> Option<(&[ConfigOption], &[ModeInfo])> {
        if self.active_agent_backend_id() == backend
            && self.agent.transcript.session_id.as_deref() == Some(sid)
        {
            return Some((&self.agent.config_options, &self.agent.modes));
        }
        let slot =
            self.agent.parallel_sessions.values().find(|s| {
                s.backend == backend && s.transcript.session_id.as_deref() == Some(sid)
            })?;
        Some((&slot.config_options, &slot.modes))
    }

    /// 【Winc Agent】【权限路由】返回 `config_id` 是否属于 backend 上 sid 会话的权限配置。
    pub(super) fn is_session_mode(&self, backend: &str, sid: &str, config_id: &str) -> bool {
        self.session_modes(backend, sid)
            .and_then(|(options, _)| mode_option(options))
            .is_some_and(|o| o.id == config_id)
    }

    /// 【Winc Agent】【权限路由】向 backend 的 sid 会话发送 desired，返回成功入队的模式标识。
    pub(super) fn send_session_mode(
        &self,
        backend: &str,
        sid: &str,
        desired: &str,
    ) -> Option<String> {
        let (options, modes) = self.session_modes(backend, sid)?;
        let (id, cmd) = command(sid, options, modes, desired)?;
        self.agent
            .host
            .as_ref()?
            .send_to(backend, cmd)
            .then_some(id)
    }

    /// 【Winc Agent】【权限偏好】返回 backend 是否为可使用本地权限偏好的普通内核会话。
    fn uses_builtin_mode(&self, backend: &str) -> bool {
        backend == "builtin"
            && self.agent.active_bot.is_none()
            && self.agent.pending_bot_bind.is_none()
    }

    /// 【Winc Agent】【权限恢复】仅在 backend 的 sid 就绪时恢复内核明确支持的偏好，无返回值。
    pub(super) fn restore_builtin_mode(&self, backend: &str, sid: &str) {
        // 1. 【共享服务】【保留权限】共享会话权限由服务端/其他入口决定，恢复时不得被本地偏好重设
        if self
            .agent
            .host
            .as_ref()
            .is_some_and(|host| host.is_shared_backend(backend) || host.is_shared_session(sid))
        {
            return;
        }
        if self.uses_builtin_mode(backend)
            && let Some(pref) = self.agent.preferred_execution_mode.as_deref()
            && !self.agent.current_mode.eq_ignore_ascii_case(pref)
            && choices(&self.agent.config_options, &self.agent.modes)
                .iter()
                .any(|m| m.id.eq_ignore_ascii_case(pref))
        {
            self.send_session_mode(backend, sid, pref);
        }
    }

    /// 【Winc Agent】【权限切换】按 `mode_id` 更新前台会话，等待后端回报实际状态，无返回值。
    pub(crate) fn apply_agent_mode(&mut self, mode_id: &str) {
        let backend = self.active_agent_backend_id();
        let Some(id) = self
            .agent
            .transcript
            .session_id
            .as_deref()
            .and_then(|sid| self.send_session_mode(&backend, sid, mode_id))
        else {
            self.agent
                .push_toast(format!("当前会话无法切换到权限模式 `{mode_id}`"), false);
            self.request_redraw();
            return;
        };
        if self.uses_builtin_mode(&backend) {
            self.agent.preferred_execution_mode = Some(id.clone());
            self.agent.prefs.execution_mode = Some(id);
            self.agent.prefs.save();
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_agent::acp::ConfigChoice;

    /// 【Winc Agent】【权限回归】无参数，验证双协议冲突、空能力与旧协议原始标识，无返回值。
    #[test]
    fn config_choices_override_stale_legacy_modes() {
        let legacy = [ModeInfo {
            id: "yolo".into(),
            name: String::new(),
            description: String::new(),
        }];
        let mut opt = ConfigOption {
            id: "permissionMode".into(),
            category: "mode".into(),
            name: String::new(),
            current_value: "plan".into(),
            options: vec![ConfigChoice {
                value: "plan".into(),
                name: "Plan".into(),
                description: String::new(),
            }],
        };
        assert!(command("s", &[], &[], "yolo").is_none());
        assert!(command("s", std::slice::from_ref(&opt), &legacy, "yolo").is_none());
        assert!(
            matches!(command("s", std::slice::from_ref(&opt), &legacy, "PLAN"),
            Some((_, AcpCommand::SetConfigOption { session_id, config_id, value })) if session_id == "s" && config_id == "permissionMode" && value == "plan")
        );
        opt.options.clear();
        assert!(command("s", &[opt], &legacy, "yolo").is_none());
        assert!(
            matches!(command("s", &[], &legacy, "YOLO"), Some((_, AcpCommand::SetMode { mode_id, .. })) if mode_id == "yolo")
        );
    }
}
