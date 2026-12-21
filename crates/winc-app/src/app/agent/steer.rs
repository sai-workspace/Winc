//! Agent 用户气泡写入辅助：根据当前忙碌状态区分普通用户消息与并发插话（Steer）。

use winc_agent::transcript::ImageChip;

use super::AgentState;

/// 将用户消息写入当前会话记录，忙碌期间自动标记为并发插话以供回合折叠识别。
///
/// 参数:
/// - `agent`: 当前前台 Agent 状态
/// - `text`: 展示用用户消息文本
/// - `images`: 消息附带的图片芯片
///
/// 返回:
/// - 无返回值
pub(super) fn push_user_or_steer(agent: &mut AgentState, text: String, images: Vec<ImageChip>) {
    if agent.busy {
        agent.transcript.push_steer_user(text, images);
    } else {
        agent.transcript.push_user(text, images);
    }
}
