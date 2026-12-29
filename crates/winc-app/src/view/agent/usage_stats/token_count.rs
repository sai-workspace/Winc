//! 【Winc Agent】【Token 单位】优先采用用户选择的单位，展开明细仍使用精确计数。

use winc_agent::usage_stats::{compact, grouped};
use winc_config::TokenUnit;
use winc_i18n::Locale;

#[derive(Clone, Copy)]
pub(super) struct TokenFormat {
    pub unit: TokenUnit,
    exact_when_wide: bool,
}

impl TokenFormat {
    /// 【Winc Agent】【用量格式】按偏好选项 selected 和界面语言 locale 返回本帧共用的显示规则。
    pub(super) fn new(locale: Locale, selected: Option<TokenUnit>) -> Self {
        Self {
            unit: selected.unwrap_or(match locale {
                Locale::ZhCn => TokenUnit::Chinese,
                Locale::EnUs => TokenUnit::International,
            }),
            exact_when_wide: selected.is_none() && locale == Locale::EnUs,
        }
    }

    /// 【Winc Agent】【用量格式】按紧凑布局标志 short 返回计数函数，手动选择后宽窄栏使用同一单位。
    pub(super) fn formatter(self, short: bool) -> fn(u64) -> String {
        match self.unit {
            TokenUnit::Chinese => chinese,
            TokenUnit::International if self.exact_when_wide && !short => grouped,
            TokenUnit::International => compact,
        }
    }
}

/// 【Winc Agent】【中文计数】将 Token 数 n 换算成中文单位，返回最多四位有效数字、两位小数的读数。
fn chinese(n: u64) -> String {
    if n < 10_000 {
        return grouped(n);
    }
    // 1. 【Winc Agent】【单位换算】使用整数四舍五入，进位到一万时按原值换算下一级单位
    let value = u128::from(n);
    let mut base = 10_000;
    for unit in ["万", "亿", "万亿", "京"] {
        let scale = match value / base {
            0..=99 => 100,
            100..=999 => 10,
            _ => 1,
        };
        let rounded = (value * scale + base / 2) / base;
        if rounded < 10_000 * scale {
            // 2. 【Winc Agent】【小数显示】仅转换已舍入的小整数，省略小数末尾的零
            let number = rounded as f64 / scale as f64;
            return format!("{number}{unit}");
        }
        base *= 10_000;
    }
    grouped(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【Winc Agent】【中文读数】无参数，验证宽窄布局使用相同的精度和单位，无返回值。
    #[test]
    fn chinese_tokens_keep_small_counts_and_trim_decimal_zeros() {
        for short in [false, true] {
            let tokens = TokenFormat::new(Locale::ZhCn, None).formatter(short);
            for (n, expected) in [
                (0, "0"),
                (999, "999"),
                (1_000, "1,000"),
                (9_999, "9,999"),
                (10_000, "1万"),
                (10_049, "1万"),
                (10_050, "1.01万"),
                (19_732, "1.97万"),
                (123_000, "12.3万"),
                (867_686, "86.77万"),
                (3_671_801, "367.2万"),
                (10_990_637, "1099万"),
                (123_456_789, "1.23亿"),
                (1_000_000_000, "10亿"),
            ] {
                assert_eq!(tokens(n), expected, "{n}");
            }
        }
    }

    /// 【Winc Agent】【进位边界】无参数，验证临界值进位及最大计数不会溢出，无返回值。
    #[test]
    fn chinese_tokens_promote_rounded_units_without_overflow() {
        let tokens = TokenFormat::new(Locale::ZhCn, None).formatter(true);
        assert_eq!(tokens(99_994_999), "9999万");
        assert_eq!(tokens(99_995_000), "1亿");
        assert_eq!(tokens(100_000_000), "1亿");
        assert_eq!(tokens(999_999_999_999), "1万亿");
        assert_eq!(tokens(u64::MAX), "1845京");
    }

    /// 【Winc Agent】【英文读数】无参数，验证英文界面保留原有缩写和千位分组，无返回值。
    #[test]
    fn english_tokens_keep_the_original_width_rules() {
        let format = TokenFormat::new(Locale::EnUs, None);
        let short = format.formatter(true);
        let wide = format.formatter(false);
        assert_eq!(short(19_732), "19.7K");
        assert_eq!(short(10_990_637), "11M");
        assert_eq!(wide(10_990_637), "10,990,637");
    }

    /// 【Winc Agent】【手动选择】无参数，验证中英文界面在不同宽度下均遵循用户指定的单位，无返回值。
    #[test]
    fn selected_unit_overrides_language_and_width() {
        for locale in Locale::ALL {
            for short in [true, false] {
                let cn = TokenFormat::new(locale, Some(TokenUnit::Chinese)).formatter(short);
                let intl =
                    TokenFormat::new(locale, Some(TokenUnit::International)).formatter(short);
                assert_eq!(cn(3_500_000), "350万");
                assert_eq!(intl(3_500_000), "3.5M");
                assert_eq!(cn(1_200_000_000), "12亿");
                assert_eq!(intl(1_200_000_000), "1.2B");
                assert_eq!(intl(12_500), "12.5K");
            }
        }
    }
}
