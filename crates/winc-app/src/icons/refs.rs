//! 分支、引用与工作树图标。

use super::*;

/// 绘制小号分支图标，约 10×10：图形与 `git` 相同，用于状态栏与侧栏分支名旁的小号文字。
pub fn branch_small(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    draw(frame, Icon::GitBranch, center, 10.08, 1.25, color, clip);
}

/// 日志中引用徽章上的图标，表明引用的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefMark {
    /// 本地分支。
    Branch,
    /// 远程分支。
    Remote,
    /// 标签。
    Tag,
    /// 直接指向提交的 `HEAD`。
    Commit,
}

impl RefMark {
    /// 该种引用在图标集中的图标。
    fn icon(self) -> Icon {
        match self {
            RefMark::Branch => Icon::GitBranch,
            RefMark::Remote => Icon::Cloud,
            RefMark::Tag => Icon::Tag,
            RefMark::Commit => Icon::Commit,
        }
    }
}

/// 绘制引用徽章上的图标，约 9×9，笔宽 1 逻辑像素：与徽章中 12 号的文字相称。
///
/// 本地分支用分支图形，远程分支是一朵云，标签是尖端朝左的吊牌，直接指向提交的 `HEAD` 是提交图
/// 中的一个节点。
pub fn ref_mark(
    frame: &mut Frame<'_>,
    mark: RefMark,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    // 与 [`ref_icon`] 同一个图形，按徽章缩小到约 9 逻辑像素宽。
    let extent = match mark {
        RefMark::Branch => 9.0,
        RefMark::Commit => 11.0,
        RefMark::Remote => 9.2,
        RefMark::Tag => 9.1,
    };
    draw(frame, mark.icon(), center, extent, 1.0, color, clip);
}

/// 绘制小号「拉取」图标，约 10×10，笔宽 1.25：指向左下的箭头，提交从远程落到本地。
pub fn pull_small(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (icon, extent) = (Icon::ArrowDownLeft, fit(9.0, 12.0));
    draw(frame, icon, center, extent, 1.25, color, clip);
}

/// 绘制小号「推送」图标，约 10×10，笔宽 1.25：指向右上的箭头，与 [`pull_small`] 方向相反。
pub fn push_small(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (icon, extent) = (Icon::ArrowUpRight, fit(9.0, 12.0));
    draw(frame, icon, center, extent, 1.25, color, clip);
}

/// 绘制列表各行名字前面的引用图标，约 12×10，笔宽 1.25 逻辑像素：与 [`branch_small`] 同样粗细，
/// 用在小号文字旁。图形与 [`ref_mark`] 相同，按列表的行放大，横向不再压在 9 以内。
pub fn ref_icon(
    frame: &mut Frame<'_>,
    mark: RefMark,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    let extent = match mark {
        RefMark::Branch => 10.08,
        RefMark::Remote => 12.5,
        RefMark::Tag => 12.0,
        RefMark::Commit => 13.0,
    };
    draw(frame, mark.icon(), center, extent, 1.25, color, clip);
}

/// 绘制项目徽章右下角的工作树记号，约 9×9：一个底色为 `fill` 的圆，外圈露出底面 `ring`（与徽章
/// 底色隔开），内部为圈住的分支图形。
pub fn worktree_mark(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    (ring, fill, color): (Color, Color, Color),
    clip: Rect,
) {
    let disc = |r: f32| Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r);
    frame.surface_clipped(disc(6.0), 6.0, ring, clip);
    frame.rect_clipped(disc(4.75), 4.75, fill, clip);
    // 底色圆本身就是徽章的外框，里面只画分支。
    draw(frame, Icon::GitBranch, (cx, cy), 4.86, 1.0, color, clip);
}
