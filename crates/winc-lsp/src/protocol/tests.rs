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

#[test]
fn capabilities_reads_server_version_from_server_info() {
    let with_version = capabilities(Value(
        r#"{"capabilities":{},"serverInfo":{"name":"rust-analyzer","version":" 0.3.2345\nextra"}}"#,
    ))
    .unwrap();
    assert_eq!(with_version.server_version.as_deref(), Some("0.3.2345"));

    // gopls 在 serverInfo.version 中返回序列化的 JSON 构建信息。
    let gopls = capabilities(Value(
        r#"{"capabilities":{},"serverInfo":{"name":"gopls","version":"{\"GoVersion\":\"go1.24.0\",\"Main\":{\"Path\":\"golang.org/x/tools/gopls\",\"Version\":\"v0.18.1\"}}"}}"#,
    ))
    .unwrap();
    assert_eq!(gopls.server_version.as_deref(), Some("v0.18.1"));

    let raw_json_without_version = capabilities(Value(
        r#"{"capabilities":{},"serverInfo":{"name":"x","version":"{\"GoVersion\":\"go1.24.0\"}"}}"#,
    ))
    .unwrap();
    assert_eq!(raw_json_without_version.server_version, None);

    let without_version = capabilities(Value(r#"{"capabilities":{}}"#)).unwrap();
    assert_eq!(without_version.server_version, None);
}
