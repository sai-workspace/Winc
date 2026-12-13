//! 【Winc Agent】【对话检索】筛选已打开和可恢复的历史会话。
use super::*;
use crate::app::agent::sessions::ThreadStatusKind;

/// 【Winc Agent】【会话列表】在 pane 内按 st 的条件显示状态、项目和模型，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    let r = pane.row(32.0);
    let clear = !st.query.text().is_empty();
    let w = if clear { r.w - 64.0 } else { r.w };
    pane.input(
        Rect::new(r.x, r.y, w, r.h),
        &mut st.query,
        "搜索标题、项目、模型或后端",
        Hit::Action(A::Field(Field::Query)),
        st.field == Some(Field::Query),
    );
    if clear {
        pane.button(
            Rect::new(r.right() - 56.0, r.y, 56.0, r.h),
            "清空",
            Hit::Action(A::Clear),
            false,
        );
    }
    pane.y += 10.0;
    let tabs = [
        ("全部", SessionFilter::All),
        ("已打开", SessionFilter::Open),
        ("运行中", SessionFilter::Running),
        ("待处理", SessionFilter::Waiting),
        ("历史", SessionFilter::History),
    ];
    let row = pane.row(32.0);
    let w = (row.w / 5.0).min(96.0);
    for (i, (text, filter)) in tabs.iter().enumerate() {
        pane.tab(
            Rect::new(row.x + i as f32 * w, row.y, w, row.h),
            text,
            Hit::Action(A::Filter(*filter)),
            st.filter == *filter,
        );
    }
    pane.divider();
    st.session_rows.clear();
    let rows = st.sessions(pane.app);
    pane.y += 10.0;
    pane.caption(&format!("{} 条对话", rows.len()));
    if rows.is_empty() {
        pane.title("没有符合条件的对话");
        pane.caption("可以更换状态筛选或清空关键词。");
    }
    for (i, row) in rows {
        let r = pane.row(62.0);
        if r.bottom() < pane.clip.y || r.y >= pane.clip.bottom() {
            continue;
        }
        st.session_rows.insert(i, row.clone());
        if pane.hit(r, Hit::Action(A::Session(i))) || row.is_active {
            pane.frame
                .rect_clipped(r.inset(0.0, 1.0), 7.0, pane.p.hover, pane.clip);
        }
        let (status, color) = match row.status {
            ThreadStatusKind::WaitingInput => ("待处理", pane.p.warning),
            ThreadStatusKind::Running => ("运行中", pane.p.git_added),
            ThreadStatusKind::ActiveIdle if row.is_active => ("当前", pane.p.accent),
            ThreadStatusKind::ActiveIdle => ("已打开", pane.p.text_muted),
            ThreadStatusKind::Inactive => ("恢复", pane.p.text_muted),
        };
        pane.label(
            Rect::new(r.x + 10.0, r.y + 6.0, r.w - 86.0, 25.0),
            &row.title,
            pane.p.text,
            false,
        );
        pane.label(
            Rect::new(r.right() - 61.0, r.y + 6.0, 58.0, 25.0),
            status,
            color,
            true,
        );
        let meta = [
            winc_agent::backend_display_badge(&row.backend),
            row.subtitle,
            row.cwd,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   ");
        pane.label(
            Rect::new(r.x + 10.0, r.y + 31.0, r.w - 20.0, 22.0),
            &meta,
            pane.p.text_muted,
            true,
        );
    }
}
