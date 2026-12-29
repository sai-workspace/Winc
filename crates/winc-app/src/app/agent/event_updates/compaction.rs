//! 【上下文压缩】【结果展示】将内核确认的摘要或压缩统计写入所属会话。

use winc_agent::Transcript;
use winc_agent::acp::CompactionReport;
use winc_agent::usage_stats::grouped;
use winc_i18n::t;

/// 【上下文压缩】【记录结果】将 report 作为独立压缩记录追加到 transcript，无返回值。
pub(super) fn append(transcript: &mut Transcript, report: CompactionReport) {
    let text = match report {
        CompactionReport::Summary(body) => body,
        CompactionReport::Micro {
            folded_tools,
            image_entries,
            tokens_saved,
        } => {
            let mut parts = Vec::with_capacity(3);
            if folded_tools > 0 {
                parts.push(t!("agent-compaction-tools", count = folded_tools));
            }
            if image_entries > 0 {
                parts.push(t!("agent-compaction-images", count = image_entries));
            }
            if tokens_saved > 0 {
                parts.push(t!("agent-compaction-saved", count = grouped(tokens_saved)));
            }
            parts.join(" · ")
        }
        CompactionReport::Snip { tokens_before: 0 } => t!("agent-compaction-snip").to_owned(),
        CompactionReport::Snip { tokens_before } => {
            t!(
                "agent-compaction-snip-before",
                count = grouped(tokens_before)
            )
        }
    };
    transcript.push_compaction_result(text);
}
