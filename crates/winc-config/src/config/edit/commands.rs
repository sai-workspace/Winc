//! 【语言服务】【配置写入】序列化命令并在原文中更新有变化的字段。

use super::{Edit, Json, LspCommand, Node, comma, insert, quoted, remove};

/// 只修改有变化的部分，无法逐项修改时由调用方替换这一种语言的值。
pub(super) fn update_value(
    text: &str,
    old: &Node,
    before: &[LspCommand],
    after: &[LspCommand],
    edits: &mut Vec<Edit>,
) -> Option<()> {
    if let Some(items) = old.items() {
        return update_array(text, old, items, before, after, edits);
    }
    if let [first] = before
        && let [head, rest @ ..] = after
        && first == head
        && !rest.is_empty()
        && Json::parse_jsonc(&text[old.start..old.end]).is_some_and(|(value, _)| {
            LspCommand::parse(&value, &mut crate::problem::Pending::default().root()).is_some()
        })
    {
        edits.push((old.start..old.start, "[".into()));
        edits.push((
            old.end..old.end,
            format!(", {}]", entries_text(rest, text, None)),
        ));
        return Some(());
    }
    if let [entry] = after {
        return update_entry(text, old, before.first(), entry, edits);
    }
    None
}

/// 拼接命令列表，重排时按命令匹配原对象，保留其中的未识别字段。
pub(super) fn entries_text(entries: &[LspCommand], text: &str, old: Option<&Node>) -> String {
    let mut originals = Vec::new();
    if let Some(old) = old {
        for node in old.items().unwrap_or_else(|| std::slice::from_ref(old)) {
            let source = &text[node.start..node.end];
            if let Some((value, _)) = Json::parse_jsonc(source)
                && let Some(command) =
                    LspCommand::parse(&value, &mut crate::problem::Pending::default().root())
                && !originals.iter().any(|(other, _, _)| *other == command)
            {
                originals.push((command, source, value));
            }
        }
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            if let Some((_, source, _)) = originals.iter().find(|(old, _, _)| old == entry) {
                return (*source).to_owned();
            }
            let original = originals
                .get(index)
                .filter(|(old, _, _)| !entries.contains(old))
                .map(|(_, _, value)| value);
            command_text(entry, original)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// 按字段顺序生成单条命令的紧凑文本。
fn command_text(entry: &LspCommand, original: Option<&Json>) -> String {
    let mut value = entry.json();
    if let Json::Object(fields) = &mut value
        && let Some(Json::Object(previous)) = original
    {
        for (name, field) in previous {
            if !crate::run::SERVER_FIELDS.contains(&name.as_str()) {
                fields.insert(name.clone(), field.clone());
            }
        }
    }
    if value.as_object().is_none() {
        return value.compact();
    }
    let fields = command_fields(&value)
        .map(|(name, v)| format!("{}:{}", quoted(name), v.compact()))
        .collect::<Vec<_>>();
    format!("{{{}}}", fields.join(","))
}

/// 依次列出命令、参数、环境变量和未识别字段。
fn command_fields(value: &Json) -> impl Iterator<Item = (&str, &Json)> {
    let names = crate::run::SERVER_FIELDS;
    let known = names
        .iter()
        .filter_map(|&name| Some((name, value.get(name)?)));
    let other = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| !names.contains(&name.as_str()))
        .map(|(name, v)| (name.as_str(), v));
    known.chain(other)
}

/// 只在语言服务器命令对象中按命令、参数、环境变量的顺序写出字段。
pub(in crate::config) fn write_field(
    out: &mut String,
    section: &str,
    key: &str,
    value: &Json,
    indent: usize,
) {
    let path: &[Option<&str>] = match (section, key) {
        ("lsp", "commands") => &[None],
        ("remote", "hosts") => &[None, Some("lspCommands"), None],
        _ => return value.write_into(out, indent),
    };
    write_commands(out, value, indent, path);
}

/// 沿配置路径写出命令，其他字段按原规则序列化。
fn write_commands(out: &mut String, value: &Json, indent: usize, path: &[Option<&str>]) {
    use crate::json::{write_block, write_object};
    match (value, path.split_first()) {
        (Json::Object(map), Some((field, rest))) => {
            let pairs = map.iter().map(|(k, v)| (k.as_str(), (k, v)));
            write_object(out, indent, pairs, |out, (name, v), indent| {
                if field.is_none_or(|f| f == name) {
                    write_commands(out, v, indent, rest);
                } else {
                    v.write_into(out, indent);
                }
            });
        }
        (Json::Array(items), None) => write_block(out, indent, ['[', ']'], items, |out, item| {
            write_commands(out, item, indent + 1, &[]);
        }),
        (Json::Object(_), None) => {
            write_object(out, indent, command_fields(value), |out, v, indent| {
                v.write_into(out, indent)
            })
        }
        _ => value.write_into(out, indent),
    }
}

/// 修改命令和参数；仅在本次明确修改环境变量时写回 `env`，保留其他字段和注释。
fn update_entry(
    text: &str,
    node: &Node,
    before: Option<&LspCommand>,
    entry: &LspCommand,
    edits: &mut Vec<Edit>,
) -> Option<()> {
    let json = entry.json();
    if node.members().is_none() || json.as_object().is_none() {
        edits.push((node.start..node.end, command_text(entry, None)));
        return Some(());
    }
    let env_changed = before.is_none_or(|old| old.env != entry.env);
    let mut removed = Vec::new();
    let mut inserted = Vec::new();
    for name in ["command", "args"]
        .into_iter()
        .chain(env_changed.then_some("env"))
    {
        match (node.get(name), json.get(name)) {
            (Some(old), Some(value)) => {
                if Json::parse_jsonc(&text[old.start..old.end])?.0 != *value {
                    edits.push((old.start..old.end, value.compact()));
                }
            }
            (Some(_), None) => removed.push(name),
            (None, Some(value)) => inserted.push(format!("{}: {}", quoted(name), value.compact())),
            _ => {}
        }
    }
    if !removed.is_empty() {
        remove(text, node, &removed, edits)?;
    }
    if !inserted.is_empty() {
        insert(node, inserted.join(", "), edits)?;
    }
    Some(())
}

/// 保留未编辑的数组元素及其间的注释。
fn update_array(
    text: &str,
    array: &Node,
    items: &[Node],
    before: &[LspCommand],
    after: &[LspCommand],
    edits: &mut Vec<Edit>,
) -> Option<()> {
    // 数组中可能含有已被解析器跳过的空行和重复命令。
    let mut slots = Vec::new();
    let mut seen = Vec::new();
    for node in items {
        let value = Json::parse_jsonc(&text[node.start..node.end])?.0;
        let command = LspCommand::parse(&value, &mut crate::problem::Pending::default().root());
        let slot = command.map(|command| {
            if let Some(index) = seen.iter().position(|old| *old == command) {
                index
            } else {
                seen.push(command);
                seen.len() - 1
            }
        });
        slots.push(slot);
    }
    if seen != before {
        return None;
    }
    if after.len() == before.len() {
        for (node, slot) in items.iter().zip(slots) {
            if let Some(i) = slot
                && before[i] != after[i]
            {
                update_entry(text, node, Some(&before[i]), &after[i], edits)?;
            }
        }
    } else if let Some(added) = after.strip_prefix(before) {
        let mut entries = entries_text(added, text, None);
        let at = if let Some(last) = items.last() {
            entries.insert_str(0, ", ");
            last.end
        } else {
            array.start + 1
        };
        edits.push((at..at, entries));
    } else {
        let index = before
            .iter()
            .zip(after)
            .position(|(a, b)| a != b)
            .unwrap_or(after.len());
        if before.get(index + 1..) != after.get(index..) {
            return None;
        }
        let removed = |slot: &Option<usize>| after.is_empty() || *slot == Some(index);
        let last = slots.iter().rposition(|slot| !removed(slot));
        for (i, node) in items.iter().enumerate() {
            if removed(&slots[i]) {
                edits.push((node.start..node.end, String::new()));
            }
            if removed(&slots[i]) || last == Some(i) && i + 1 < items.len() {
                let end = items.get(i + 1).map_or(array.end - 1, |next| next.start);
                if let Some(at) = comma(text, node.end, end) {
                    edits.push((at..at + 1, String::new()));
                }
            }
        }
    }
    Some(())
}
