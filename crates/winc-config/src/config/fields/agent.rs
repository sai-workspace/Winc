//! Agent 桌面工作区配置项读写规则。

use super::*;

/// `agent` 一节。
pub(super) const AGENT: &[Field] = &[
    bool_field!("enabled", agent_enabled),
    bool_field!("submitWithEnter", agent_submit_with_enter),
    bool_field!("autoAttachActive", agent_auto_attach_active),
    bool_field!("bridgeWincAi", agent_bridge_winc_ai),
    string_field!("backend", agent_backend),
];

impl Config {
    /// 【Winc Agent】【焦点文件】读取当前配置，返回发送消息时是否自动附加编辑器位置。
    pub fn auto_attach_active_editor(&self) -> bool {
        self.agent_auto_attach_active.unwrap_or(true)
    }
}
