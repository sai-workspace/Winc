//! 【语言服务】【补全】验证标签详情与文本编辑的解析结果。

use super::*;

#[test]
fn completion_item_decodes_label_details_without_mutating_label_or_edit() {
    let raw = concat!(
        r#"{"label":"try_into","#,
        r#""labelDetails":{"detail":" (as TryInto)","description":"fn(self) -> Result<T, Self::Error>"},"#,
        r#""kind":2,"#,
        r#""insertText":"try_into"}"#,
    );
    let item = completion_item(Value(raw), None).unwrap();
    assert_eq!(item.label, "try_into");
    assert_eq!(item.insert_text.as_deref(), Some("try_into"));
    assert_eq!(
        item.label_details,
        Some(CompletionLabelDetails {
            detail: Some(" (as TryInto)".to_owned()),
            description: Some("fn(self) -> Result<T, Self::Error>".to_owned()),
        })
    );
}
