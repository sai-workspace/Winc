//! 【Winc Agent】【图片占位符】统一输入、历史编辑和消息预览中的图片标记。

use winc_i18n::Locale;

/// 根据语言 `locale` 返回图片标记中的名称。
fn image_name(locale: Locale) -> &'static str {
    match locale {
        Locale::EnUs => "Image",
        Locale::ZhCn => "图片",
        Locale::ZhHant => "圖片",
    }
}

/// 根据语言 `locale` 和附件编号 `index` 返回带方括号的图片占位文本。
fn placeholder_for(locale: Locale, index: usize) -> String {
    format!("[{} #{index}]", image_name(locale))
}

/// 按当前界面语言返回编号为 `index` 的图片占位文本。
pub(crate) fn image_placeholder_label(index: usize) -> String {
    placeholder_for(winc_i18n::locale(), index)
}

/// 按当前界面语言返回含 `count` 张图片的消息摘要。
pub(crate) fn image_count_label(count: usize) -> String {
    format!("[{} ×{count}]", image_name(winc_i18n::locale()))
}

/// 从 `label` 提取图片编号，兼容旧版中文格式，无法识别时返回 `None`。
pub(crate) fn parse_image_placeholder_seq(label: &str) -> Option<usize> {
    let inner = label.trim().strip_prefix('[')?.strip_suffix(']')?;
    ["图片 #", "圖片 #", "Image #", "图片 "]
        .iter()
        .find_map(|prefix| inner.strip_prefix(prefix))?
        .trim()
        .parse()
        .ok()
}

/// 返回 `label` 是否为支持的图片占位文本，切换语言后仍识别历史消息。
pub(crate) fn is_image_placeholder_label(label: &str) -> bool {
    parse_image_placeholder_seq(label).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【Winc Agent】【图片占位符】验证各语言的编号与旧版格式，无参数和返回值。
    #[test]
    fn image_placeholders_round_trip_without_changing_the_ui_locale() {
        for (locale, label) in [
            (Locale::ZhCn, "[图片 #1]"),
            (Locale::ZhHant, "[圖片 #1]"),
            (Locale::EnUs, "[Image #1]"),
        ] {
            assert_eq!(placeholder_for(locale, 1), label);
            assert_eq!(parse_image_placeholder_seq(label), Some(1));
            assert!(is_image_placeholder_label(label));
        }
        assert!(is_image_placeholder_label("[图片 1]"));
        assert!(!is_image_placeholder_label("[Image one]"));
    }
}
