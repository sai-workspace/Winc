//! 【Winc Agent】【用量明细】按模型或供应商对比用量占比，在选中行下方查看精确分项。

use super::*;
use crate::icons::Direction;
use std::sync::Arc;
use winc_agent::usage_stats::Group;

const BAR_H: f32 = 38.0;
const HEAD_H: f32 = 27.0;
const NOTE_H: f32 = 19.0;

pub(super) struct Layout {
    format: TokenFormat,
    count: usize,
    row_h: f32,
    columns: usize,
    expanded: Option<usize>,
    extra: f32,
    small: bool,
    note: Arc<Vec<String>>,
}

impl Layout {
    /// 【Winc Agent】【明细排版】按宽度 width、分组 page 和报表 report 在 frame 中测量行高与说明文字，返回含计数格式 format 的布局。
    pub(super) fn new(
        frame: &mut Frame<'_>,
        width: f32,
        page: &UsagePage,
        report: &Report,
        format: TokenFormat,
    ) -> Self {
        let count = page.group.rows(report).len();
        let expanded = page.expanded.filter(|&i| i < count);
        let columns = if width >= 710.0 {
            4
        } else if width >= 340.0 {
            2
        } else {
            1
        };
        let small = width < 440.0;
        Self {
            format,
            count,
            row_h: if small { 68.0 } else { 48.0 },
            columns,
            expanded,
            extra: if expanded.is_some() {
                12.0 + (8 / columns) as f32 * 43.0
            } else {
                0.0
            },
            small,
            note: wrap_text_lines(frame, t!("agent-usage-note"), 11.5, width - 2.0),
        }
    }

    /// 【Winc Agent】【表头】无参数，返回分组选项及列标题占用的高度。
    fn header(&self) -> f32 {
        BAR_H + if self.small { 0.0 } else { HEAD_H }
    }

    /// 【Winc Agent】【表格高度】无参数，返回全部条目、展开内容及口径说明所需高度。
    pub(super) fn height(&self) -> f32 {
        self.header()
            + self.row_h * self.count as f32
            + self.extra
            + 22.0
            + self.note.len() as f32 * NOTE_H
    }

    /// 【Winc Agent】【展开范围】无参数，返回展开行从标题开始到分项结束的纵向范围，供滚动定位。
    pub(super) fn expanded_bounds(&self) -> Option<(f32, f32)> {
        let start = self.header() + self.expanded? as f32 * self.row_h;
        Some((start, start + self.row_h + self.extra))
    }

    /// 【Winc Agent】【绘制明细】按 page 的分组在 frame 的 area 中绘制 report，向 app 登记 clip 内的可见行，无返回值。
    pub(super) fn draw(
        &self,
        app: &mut App,
        frame: &mut Frame<'_>,
        area: Rect,
        report: &Report,
        page: &UsagePage,
        clip: Rect,
    ) {
        if area.y >= clip.bottom() {
            return;
        }
        let palette = app.palette.clone();
        let p = &*palette;
        let choices = [
            (UsageAction::Group(GroupBy::Model), t!("agent-usage-model")),
            (
                UsageAction::Group(GroupBy::Provider),
                t!("agent-usage-provider"),
            ),
        ];
        let w = 144.0_f32.min(area.w);
        let control = Rect::new(area.right() - w, area.y, w, 28.0);
        segments(
            app,
            frame,
            control,
            &choices,
            UsageAction::Group(page.group),
            clip,
        );
        let title = Rect::new(area.x, area.y, area.w - w - 6.0, 28.0);
        if title.w >= 56.0 {
            label(
                frame,
                title,
                t!("agent-usage-details"),
                Font::ui(13.0).bold(),
                p.text,
                Align::Left,
                clip,
            );
        }
        let header = Rect::new(area.x, area.y + BAR_H, area.w, HEAD_H);
        if !self.small {
            let first = match page.group {
                GroupBy::Provider => t!("agent-usage-provider"),
                GroupBy::Model => t!("agent-usage-model"),
            };
            let cells = Cells::new(header);
            label(
                frame,
                cells.name,
                first,
                Font::ui(11.5),
                p.text_muted,
                Align::Left,
                clip,
            );
            cells.numbers(frame, p, None, self.format, clip);
            divider(frame, p, header, clip);
        }
        // 1. 【Winc Agent】【可见行】折叠行与展开区分别裁剪，展开区不会误触下一个模型
        let mut y = area.y + self.header();
        for (index, group) in page.group.rows(report).iter().enumerate() {
            if y >= clip.bottom() {
                return;
            }
            let row = Rect::new(area.x, y, area.w, self.row_h);
            y += self.row_h;
            let open = self.expanded == Some(index);
            if row.bottom() > clip.y {
                let hot = hit(app, UsageAction::Expand(index), row, clip);
                if hot || open {
                    frame.rect_clipped(row.inset(0.0, 1.0), 6.0, p.hover, clip);
                }
                let dir = if open {
                    Direction::Down
                } else {
                    Direction::Right
                };
                icons::chevron(
                    frame,
                    (row.x + 9.0, center(row).1),
                    3.8,
                    dir,
                    p.text_muted,
                    clip,
                );
                let share = if report.totals.tokens() == 0 {
                    None
                } else {
                    Some(group.totals.tokens() as f32 / report.totals.tokens() as f32)
                };
                draw_row(frame, p, row, group, share, self.format, clip);
            }
            if open {
                let extra = Rect::new(area.x, y, area.w, self.extra);
                self.detail(frame, p, extra, group.totals, clip);
                y += self.extra;
            }
            divider(frame, p, Rect::new(area.x, y - 1.0, area.w, 1.0), clip);
        }
        // 2. 【Winc Agent】【统计口径】复用测量时的折行结果，确保滚动到底时说明完整可见
        let mut line = Rect::new(area.x, y + 9.0, area.w, NOTE_H);
        for text in self.note.iter() {
            label(
                frame,
                line,
                text,
                Font::ui(11.5),
                p.text_muted,
                Align::Left,
                clip,
            );
            line.y += NOTE_H;
        }
    }

    /// 【Winc Agent】【展开分项】将当前行用量 v 在 frame 的 area 内按主题 p 分栏绘制，限制在 clip 内，无返回值。
    fn detail(&self, frame: &mut Frame<'_>, p: &Palette, area: Rect, v: Totals, clip: Rect) {
        let cells = [
            (t!("agent-usage-input"), grouped(v.input)),
            (t!("agent-usage-output"), grouped(v.output)),
            (t!("agent-usage-reasoning"), grouped(v.reasoning)),
            (t!("agent-usage-tokens"), grouped(v.tokens())),
            (t!("agent-usage-read"), grouped(v.read)),
            (t!("agent-usage-write"), grouped(v.write)),
            (t!("agent-usage-hit"), v.hit_rate()),
            (
                t!("agent-usage-coverage"),
                format!("{} / {}", grouped(v.priced), grouped(v.calls)),
            ),
        ];
        let col = (area.w - 16.0) / self.columns as f32;
        for (i, (caption, number)) in cells.into_iter().enumerate() {
            let x = area.x + 18.0 + (i % self.columns) as f32 * col;
            let y = area.y + 6.0 + (i / self.columns) as f32 * 43.0;
            let cell = Rect::new(x, y, col - 12.0, 18.0);
            label(
                frame,
                cell,
                caption,
                Font::ui(11.5),
                p.text_muted,
                Align::Left,
                clip,
            );
            label(
                frame,
                Rect::new(x, cell.bottom(), cell.w, 20.0),
                &number,
                Font::ui(12.0),
                p.text,
                Align::Left,
                clip,
            );
        }
    }
}

/// 【Winc Agent】【行分隔】在 frame 中为 row 绘制主题 p 的细分隔线，限制在 clip 内，无返回值。
fn divider(frame: &mut Frame<'_>, p: &Palette, row: Rect, clip: Rect) {
    frame.rect_clipped(
        Rect::new(row.x, row.bottom() - 1.0, row.w, 1.0),
        0.0,
        ui::soft_divider(p),
        clip,
    );
}

struct Cells {
    name: Rect,
    values: [Rect; 4],
}

impl Cells {
    /// 【Winc Agent】【列宽】按 row 宽度生成表头与数据共用的列边界，窄屏将数值放到第二行。
    fn new(row: Rect) -> Self {
        let small = row.w < 440.0;
        let width = if small {
            row.w - 24.0
        } else {
            (row.w * 0.64).clamp(284.0, 525.0)
        };
        let mut x = row.right() - width - 4.0;
        let name = if small {
            Rect::new(row.x + 19.0, row.y, row.w - 22.0, 40.0)
        } else {
            Rect::new(row.x + 19.0, row.y, x - row.x - 25.0, row.h)
        };
        let values = [0.20, 0.26, 0.27, 0.27].map(|frac| {
            let w = width * frac;
            let cell = if small {
                Rect::new(x, row.y + 40.0, w - 2.0, 23.0)
            } else {
                Rect::new(x + 3.0, row.y, w - 6.0, row.h)
            };
            x += w;
            cell
        });
        Self { name, values }
    }

    /// 【Winc Agent】【数字列】按计数格式 format 在 frame 中绘制 data 的用量和占比或列头，使用主题 p 和裁剪区域 clip，无返回值。
    fn numbers(
        &self,
        frame: &mut Frame<'_>,
        p: &Palette,
        data: Option<(Totals, Option<f32>)>,
        format: TokenFormat,
        clip: Rect,
    ) {
        let [calls, tokens, share, cost] = self.values;
        let mut print = |r, value: &str, color| {
            label(frame, r, value, Font::ui(11.5), color, Align::Right, clip)
        };
        let Some((v, fraction)) = data else {
            print(calls, t!("agent-usage-calls"), p.text_muted);
            print(tokens, "Token", p.text_muted);
            print(share, t!("agent-usage-share"), p.text_muted);
            print(cost, t!("agent-usage-cost"), p.text_muted);
            return;
        };
        let narrow = calls.h < 30.0;
        let calls_text = if narrow {
            format!("{}×", compact(v.calls))
        } else {
            grouped(v.calls)
        };
        let format_tokens = format.formatter(tokens.w < 86.0);
        print(calls, &calls_text, p.text_muted);
        print(tokens, &format_tokens(v.tokens()), p.text);
        print(cost, &v.cost(), p.text);
        let pct = fraction.map_or_else(|| "—".to_owned(), |f| format!("{:.1}%", f * 100.0));
        print(share, &pct, p.text_muted);
        if let Some(f) = fraction
            && share.w > 79.0
        {
            let track = Rect::new(share.x + 4.0, center(share).1 - 2.0, share.w - 55.0, 4.0);
            ui::draw_progress_bar(
                frame,
                track,
                f,
                ui::neutral_selected(p, p.editor_bg),
                p.accent,
                clip,
            );
        }
    }
}

/// 【Winc Agent】【分组名称】按 group、占比 share 和计数格式 format 在 frame 的 row 内绘制名称及数字，使用主题 p 和裁剪范围 clip，无返回值。
fn draw_row(
    frame: &mut Frame<'_>,
    p: &Palette,
    row: Rect,
    group: &Group,
    share: Option<f32>,
    format: TokenFormat,
    clip: Rect,
) {
    let cells = Cells::new(row);
    let name = cells.name;
    let text = Font::ui(12.0);
    if group.model.is_empty() {
        label(
            frame,
            name,
            &group.provider,
            text,
            p.text,
            Align::Left,
            clip,
        );
    } else {
        label(
            frame,
            Rect::new(name.x, center(name).1 - 19.0, name.w, 21.0),
            &group.model,
            text,
            p.text,
            Align::Left,
            clip,
        );
        label(
            frame,
            Rect::new(name.x, center(name).1 + 1.0, name.w, 18.0),
            &group.provider,
            Font::ui(11.0),
            p.text_muted,
            Align::Left,
            clip,
        );
    }
    cells.numbers(frame, p, Some((group.totals, share)), format, clip);
}
