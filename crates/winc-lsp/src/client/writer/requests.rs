//! 【语言服务】【请求编码】编码编辑器发出的文档请求。

use super::*;

/// 将文档请求及其参数追加到输出缓冲区。补全详情请求保留候选的原始字段。
pub(super) fn encode_request(out: &mut String, id: RequestId, uri: &str, request: Request) {
    let (method, pos) = match &request {
        Request::Interactive(request) => {
            interactive::encode(out, id, uri, request);
            return;
        }
        Request::Raw { method, params } => {
            let _ = write!(out, r#"{{"jsonrpc":"2.0","id":{id},"method":"#);
            json::string(out, method);
            let _ = write!(out, r#","params":{params}}}"#);
            return;
        }
        Request::Hover(pos) => ("textDocument/hover", *pos),
        Request::Definition(pos) => ("textDocument/definition", *pos),
        Request::Navigate(kind, pos) => match kind.method() {
            Some(method) => (method, *pos),
            None => return,
        },
        Request::References { position, .. } => ("textDocument/references", *position),
        Request::Completion { position, .. } => ("textDocument/completion", *position),
        Request::Resolve(item) => {
            if let Some(item) = &item.original {
                let _ = write!(
                    out,
                    r#"{{"jsonrpc":"2.0","id":{id},"method":"completionItem/resolve","params":{}}}"#,
                    &item.message[item.range.clone()]
                );
            }
            return;
        }
    };
    document(out, method, uri, Some(id));
    out.push_str(r#","position":"#);
    position(out, pos);
    match request {
        Request::References {
            include_declaration,
            ..
        } => {
            let _ = write!(
                out,
                r#","context":{{"includeDeclaration":{include_declaration}}}"#
            );
        }
        Request::Completion { trigger, .. } => {
            let kind = match &trigger {
                CompletionTrigger::Invoked => 1,
                CompletionTrigger::Character(_) => 2,
                CompletionTrigger::Incomplete => 3,
            };
            let _ = write!(out, r#","context":{{"triggerKind":{kind}"#);
            if let CompletionTrigger::Character(character) = trigger {
                out.push_str(r#","triggerCharacter":"#);
                json::string(out, &character);
            }
            out.push('}');
        }
        _ => {}
    }
    out.push_str("}}");
}
