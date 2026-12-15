//! 【Winc Agent】【问答排版】统一测量题干、分段导航、选项和答案核对行。

use std::sync::Arc;

use cpui_render::Frame;
use winc_agent::acp::ElicitationFieldKind as Kind;
use winc_agent::transcript::is_generic_elicitation_message;

use super::{App, ElicitationModalState, markdown::wrap_text_lines};

pub(super) const PAD: f32 = 12.0;
pub(super) const FOOT: f32 = 44.0;
pub(super) const INPUT: f32 = 42.0;
pub(super) const GAP: f32 = 6.0;
pub(super) const LINE: f32 = 19.0;
pub(super) const SMALL: f32 = 17.0;

pub(super) struct Row {
    pub label: Arc<Vec<String>>,
    pub description: Arc<Vec<String>>,
    pub top: f32,
    pub height: f32,
    pub selected: bool,
}

pub(super) struct Layout {
    pub title: Arc<Vec<String>>,
    pub description: Arc<Vec<String>>,
    pub switch_y: f32,
    pub rows: Vec<Row>,
    pub content: f32,
    pub input: f32,
    pub multiple: bool,
}

/// 【Winc Agent】【问答排版】按 app 字体和卡宽 width 在 frame 测量 el，返回与滚动位置无关的布局。
pub(super) fn layout(
    app: &App,
    frame: &mut Frame<'_>,
    el: &ElicitationModalState,
    width: f32,
) -> Layout {
    let field = el.current_field();
    let inner = (width - PAD * 2.0).max(40.0);
    let title = if el.summary {
        "核对回答"
    } else {
        field.map_or(&*el.req.message, |f| &f.title)
    };
    let desc = field.map_or("", |f| f.description.trim());
    let note = el.req.message.trim();
    let description = if el.summary {
        String::new()
    } else {
        [note, desc]
            .into_iter()
            .filter(|s| !s.is_empty() && *s != title && !is_generic_elicitation_message(s))
            .collect::<Vec<_>>()
            .join("\n")
    };
    // 1. 标题与说明均可折行，操作栏和自填行保留独立空间
    let title = wrap_text_lines(frame, title, app.fonts.ui, inner - 26.0);
    let small = |frame: &mut Frame<'_>, text: &str, w| {
        if text.is_empty() {
            Arc::new(Vec::new())
        } else {
            wrap_text_lines(frame, text, app.fonts.ui_small, w)
        }
    };
    let description = small(frame, &description, inner - 26.0);
    let switch_y = 12.0 + title.len() as f32 * LINE + description.len() as f32 * SMALL + 30.0;
    let mut top = switch_y + if el.req.fields.len() > 1 { 34.0 } else { 0.0 };
    let mut rows = Vec::new();
    let text_width = inner - if el.summary { 72.0 } else { 50.0 };
    let mut add = |name: &str, desc: &str, selected| {
        let label = wrap_text_lines(frame, name, app.fonts.ui, text_width);
        let description = small(frame, desc, text_width);
        let height =
            (17.0 + label.len() as f32 * LINE + description.len() as f32 * SMALL).max(36.0);
        rows.push(Row {
            label,
            description,
            top,
            height,
            selected,
        });
        top += height + GAP;
    };
    // 2. 核对页与选项复用行高规则，长列表保留全部条目
    if el.summary {
        for (i, question) in el.req.fields.iter().enumerate() {
            let answer = el.answer_text(i);
            add(
                &question.title,
                if answer.is_empty() {
                    "未作答"
                } else {
                    &answer
                },
                !answer.is_empty(),
            );
        }
    } else if let Some(field) = field {
        let picked = &el.selections[el.field_index];
        match &field.kind {
            Kind::SingleSelect(opts) | Kind::MultiSelect { options: opts, .. } => {
                for (i, option) in opts.iter().enumerate() {
                    add(&option.label, &option.description, picked.contains(&i));
                }
            }
            Kind::Boolean { default } => {
                let yes = if picked.is_empty() {
                    *default
                } else {
                    picked.contains(&0)
                };
                add("是", "", yes);
                add("否", "", !yes);
            }
            _ => {}
        }
    }
    Layout {
        title,
        description,
        switch_y,
        rows,
        content: top,
        input: if el.accepts_text() { INPUT } else { 0.0 },
        multiple: matches!(field.map(|f| &f.kind), Some(Kind::MultiSelect { .. })),
    }
}
