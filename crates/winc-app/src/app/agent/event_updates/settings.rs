//! 【Winc Agent】【偏好应用】仅对非共享会话自动套用用户偏好的思考深度。

use winc_agent::acp::AcpCommand;

use super::super::App;

impl App {
    /// 为当前前台标签自动套用用户偏好的思考深度。
    pub(in crate::app::agent) fn apply_agent_preferred_settings(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        let backend = self.active_agent_backend_id();
        // 1. 【共享服务】【保留设置】恢复共享或 daemon Bot 会话时不由本地偏好重设服务端配置与权限
        if backend == "daemon"
            || self.agent.host.as_ref().is_some_and(|host| {
                host.is_shared_backend(&backend) || host.is_shared_session(&sid)
            })
        {
            return;
        }
        if let Some(level) = self.agent.preferred_thought_level.clone()
            && let Some(opt) = self
                .agent
                .config_options
                .iter()
                .find(|c| c.id == "thought_level" || c.category == "thought_level")
        {
            let cur_key = format!("{backend}:{sid}:{}", self.current_agent_model_label());
            if self.agent.last_auto_applied_thought.as_deref() != Some(cur_key.as_str()) {
                self.agent.last_auto_applied_thought = Some(cur_key);
                if opt.current_value != level
                    && opt.options.iter().any(|o| o.value == level)
                    && let Some(host) = &self.agent.host
                {
                    let _ = host.send_to(
                        &backend,
                        AcpCommand::SetConfigOption {
                            session_id: sid.clone(),
                            config_id: opt.id.clone(),
                            value: level,
                        },
                    );
                }
            }
        }
    }
}
