//! 【Winc Agent】【前后台流式更新与回合收尾路由】按职责拆分为前后台增量、收尾与偏好应用子模块。

mod background;
mod compaction;
mod finish;
mod foreground;
mod settings;

use super::ide_bridge::strip_active_editor_tag;

/// 【Winc Agent】【消息回放】按原时间 `sent_at_ms` 将 `text` 与 `images` 合并至 `transcript`，隐藏自动附加的文件位置，无返回值。
pub(super) fn append_user_chunk(
    transcript: &mut winc_agent::Transcript,
    text: &str,
    images: Vec<winc_agent::acp::ToolImage>,
    sent_at_ms: Option<i64>,
) {
    // 1. 【Winc Agent】【消息回放】先合并分段，兼容标记与正文分开发送
    transcript.append_user_chunk_at(text, images, sent_at_ms);
    // 2. 【Winc Agent】【消息回放】复制、编辑与复用消息均读取同一份展示文本
    if let Some(entry) = transcript.entries.last_mut()
        && let Some(body) = strip_active_editor_tag(&entry.text)
    {
        entry.text.drain(..entry.text.len() - body.len());
    }
}
