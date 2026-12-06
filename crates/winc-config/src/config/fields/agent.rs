//! Agent 桌面工作区配置项读写规则。

use super::*;

/// `agent` 一节。
pub(super) const AGENT: &[Field] = &[
    bool_field!("enabled", agent_enabled),
    bool_field!("submitWithEnter", agent_submit_with_enter),
    bool_field!("bridgeWincAi", agent_bridge_winc_ai),
    string_field!("backend", agent_backend),
];
