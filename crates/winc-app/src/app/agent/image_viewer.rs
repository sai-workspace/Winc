//! 【Winc Agent】【内置图片查看器状态机与交互控制】
//! 负责解码输入框缩略图、用户气泡附图与历史编辑附图为完整 RGBA 位图，提供：
//! 1. 鼠标左键拖拽平移（带边界保底防止拖出视口）；
//! 2. 滚轮以指针为锚点平滑缩放、按钮阶梯缩放、适应窗口与 1:1 切换；
//! 3. 无损 90° 顺/逆时针像素旋转与缓存复用；
//! 4. 快捷键（`Esc` 关闭、`+`/`-` 缩放、`0` 适配、`1` 100%、`R`/`Shift+R` 旋转、方向键微调）及外部系统看图回退。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_render::Rect;
use winc_preview::image::Pixels;

use super::composer_atoms::materialize_image_for_view;
use super::modals::AgentModal;
use super::App;
use crate::app::{Drag, Focus};

/// 最小缩放倍率（10%）。
pub(crate) const IMAGE_VIEWER_MIN_ZOOM: f32 = 0.10;
/// 最大缩放倍率（800%）。
pub(crate) const IMAGE_VIEWER_MAX_ZOOM: f32 = 8.0;
/// 按钮单次缩放步进倍率。
const BUTTON_ZOOM_STEP: f32 = 1.25;
/// 滚轮每 120 逻辑像素对应的缩放倍率基数。
const WHEEL_ZOOM_BASE: f32 = 1.18;
/// 拖拽平移时至少保留在画布内的图像边长（逻辑像素）。
const PAN_KEEP_VISIBLE_PX: f32 = 48.0;

/// 图片查看器内部可点击交互控件标识（复用单一 `AgentHit::ImageViewer` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageViewerHit {
    /// 图片展示画布（左键按住拖动平移，双击在适配/放大间切换）
    Stage,
    /// 缩小（-25%）
    ZoomOut,
    /// 放大（+25%）
    ZoomIn,
    /// 适配窗口并复位偏移
    ResetFit,
    /// 切换 1:1 原始像素倍率（100%）
    ActualSize,
    /// 逆时针旋转 90°
    RotateLeft,
    /// 顺时针旋转 90°
    RotateRight,
    /// 使用系统默认看图器打开原图
    OpenExternal,
}

/// 内置图片查看器浮层完整运行状态。
pub(crate) struct ImageViewerState {
    /// 顶栏展示的图片标题（如 `[图片 #1]` 或文件名）
    pub(crate) label: String,
    /// 原始文件路径（若来自本地磁盘）
    pub(crate) source_path: Option<PathBuf>,
    /// 原始 MIME 类型（仅在需要按需落盘外部打开时使用）
    pub(crate) mime_type: Option<String>,
    /// 原始 Base64 内容（无磁盘文件时按需落盘使用）
    pub(crate) base64_data: Option<String>,
    /// 原始方向未旋转的 RGBA 位图
    pub(crate) source: Arc<Pixels>,
    /// 当前旋转后的 RGBA 位图（仅在 `rotation_quarters` 变更时重算）
    pub(crate) rotated: Arc<Pixels>,
    /// 缓存的缩小位图：`((物理宽, 物理高, 旋转步数), 像素)`，缩小显示时保持抗锯齿清晰度
    pub(crate) scaled_cache: Option<((u32, u32, u8), Pixels)>,
    /// 原图是否包含半透明像素（用于决定是否铺设透明棋盘格底纹）
    pub(crate) has_transparency: bool,
    /// 顺时针 90° 旋转步数（`0 | 1 | 2 | 3`）
    pub(crate) rotation_quarters: u8,
    /// 当前逻辑缩放倍率（`1.0` 表示 100% 原始逻辑像素）
    pub(crate) zoom: f32,
    /// 是否处于自动适配画布模式（窗口变更或旋转时自动重算适配倍率）
    pub(crate) fit_mode: bool,
    /// 相对画布中心的逻辑像素平移偏移 `(dx, dy)`
    pub(crate) pan: (f32, f32),
    /// 上一帧绘制记录的画布矩形（用于滚轮锚点缩放与拖拽边界约束）
    pub(crate) stage_rect: Rect,
}

impl ImageViewerState {
    /// 基于已解码的完整 RGBA 位图构建初始查看器状态。
    ///
    /// 参数:
    /// - `label`: 展示标题
    /// - `source_path`: 可选源文件路径
    /// - `mime_type`: 可选 MIME 类型
    /// - `base64_data`: 可选 Base64 数据
    /// - `pixels`: 已解码的 RGBA8 位图
    ///
    /// 返回:
    /// - 处于自动适配居中态的 `ImageViewerState`
    pub(crate) fn new(
        label: String,
        source_path: Option<PathBuf>,
        mime_type: Option<String>,
        base64_data: Option<String>,
        pixels: Pixels,
    ) -> Self {
        let has_transparency = pixels.rgba.as_chunks::<4>().0.iter().any(|px| px[3] < 255);
        let source = Arc::new(pixels);
        Self {
            label,
            source_path,
            mime_type,
            base64_data,
            rotated: Arc::clone(&source),
            source,
            scaled_cache: None,
            has_transparency,
            rotation_quarters: 0,
            zoom: 1.0,
            fit_mode: true,
            pan: (0.0, 0.0),
            stage_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }

    /// 返回当前旋转角度（0 / 90 / 180 / 270）。
    pub(crate) const fn rotation_degrees(&self) -> u16 {
        (self.rotation_quarters as u16 % 4) * 90
    }

    /// 计算当前旋转后图片完整适配给定画布矩形的推荐倍率（不超过 100%，避免小图默认模糊）。
    ///
    /// 参数:
    /// - `stage`: 图片展示画布区域
    ///
    /// 返回:
    /// - 钳位在合法区间内的适配缩放倍率
    pub(crate) fn fit_scale(&self, stage: Rect) -> f32 {
        let rw = self.rotated.width.max(1) as f32;
        let rh = self.rotated.height.max(1) as f32;
        let avail_w = (stage.w - 32.0).max(32.0);
        let avail_h = (stage.h - 32.0).max(32.0);
        (avail_w / rw)
            .min(avail_h / rh)
            .min(1.0)
            .clamp(IMAGE_VIEWER_MIN_ZOOM, IMAGE_VIEWER_MAX_ZOOM)
    }

    /// 返回当前生效缩放倍率（`fit_mode` 下跟随画布尺寸自动适配）。
    pub(crate) fn effective_zoom(&self, stage: Rect) -> f32 {
        if self.fit_mode && stage.w > 1.0 && stage.h > 1.0 {
            self.fit_scale(stage)
        } else {
            self.zoom.clamp(IMAGE_VIEWER_MIN_ZOOM, IMAGE_VIEWER_MAX_ZOOM)
        }
    }

    /// 计算当前图片在画布中的逻辑像素外接矩形。
    ///
    /// 参数:
    /// - `stage`: 图片展示画布区域
    ///
    /// 返回:
    /// - 居于画布中心叠加 `pan` 后的图片绘制矩形
    pub(crate) fn image_rect(&self, stage: Rect) -> Rect {
        let zoom = self.effective_zoom(stage);
        let w = (self.rotated.width.max(1) as f32 * zoom).max(1.0);
        let h = (self.rotated.height.max(1) as f32 * zoom).max(1.0);
        let cx = stage.x + stage.w / 2.0 + self.pan.0;
        let cy = stage.y + stage.h / 2.0 + self.pan.1;
        Rect::new((cx - w / 2.0).round(), (cy - h / 2.0).round(), w.round(), h.round())
    }

    /// 将平移偏移钳位在安全范围内，保证图像至少留出可见边缘，永不拖失。
    pub(crate) fn clamp_pan(&mut self) {
        let stage = self.stage_rect;
        if stage.w <= 1.0 || stage.h <= 1.0 {
            return;
        }
        let zoom = self.effective_zoom(stage);
        let half_w = self.rotated.width.max(1) as f32 * zoom * 0.5;
        let half_h = self.rotated.height.max(1) as f32 * zoom * 0.5;
        let max_x = (stage.w * 0.5 + half_w - PAN_KEEP_VISIBLE_PX).max(0.0);
        let max_y = (stage.h * 0.5 + half_h - PAN_KEEP_VISIBLE_PX).max(0.0);
        self.pan.0 = self.pan.0.clamp(-max_x, max_x);
        self.pan.1 = self.pan.1.clamp(-max_y, max_y);
    }

    /// 以窗口坐标 `anchor` 为中心按倍率因子 `factor` 缩放，保持鼠标所指像素原地不动。
    ///
    /// 参数:
    /// - `factor`: 相对缩放系数（`> 1.0` 放大，`< 1.0` 缩小）
    /// - `anchor`: 可选窗口逻辑坐标锚点；为空时以画布中心为锚点
    pub(crate) fn zoom_by(&mut self, factor: f32, anchor: Option<(f32, f32)>) {
        let stage = self.stage_rect;
        let old_zoom = self.effective_zoom(stage);
        let new_zoom = (old_zoom * factor).clamp(IMAGE_VIEWER_MIN_ZOOM, IMAGE_VIEWER_MAX_ZOOM);
        self.fit_mode = false;
        self.zoom = new_zoom;

        if let Some((ax, ay)) = anchor
            && stage.w > 1.0
            && stage.h > 1.0
            && old_zoom > 0.0
        {
            let ratio = new_zoom / old_zoom;
            let stage_cx = stage.x + stage.w * 0.5;
            let stage_cy = stage.y + stage.h * 0.5;
            let vx = ax - (stage_cx + self.pan.0);
            let vy = ay - (stage_cy + self.pan.1);
            self.pan.0 = ax - stage_cx - vx * ratio;
            self.pan.1 = ay - stage_cy - vy * ratio;
        }
        self.clamp_pan();
    }

    /// 恢复为自适应窗口大小且居中（保留或按需重置旋转）。
    pub(crate) fn reset_fit(&mut self) {
        self.fit_mode = true;
        if self.stage_rect.w > 1.0 && self.stage_rect.h > 1.0 {
            self.zoom = self.fit_scale(self.stage_rect);
        } else {
            self.zoom = 1.0;
        }
        self.pan = (0.0, 0.0);
    }

    /// 切换为 1:1 原始像素比例（100%），并回中。
    pub(crate) fn set_actual_size(&mut self) {
        self.fit_mode = false;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.clamp_pan();
    }

    /// 双击画布时在「适配窗口」与「放大至 100%（若已接近 100% 则 200%）」之间快速切换。
    ///
    /// 参数:
    /// - `anchor`: 双击时的窗口逻辑坐标
    pub(crate) fn toggle_double_click_zoom(&mut self, anchor: (f32, f32)) {
        let stage = self.stage_rect;
        let fit = self.fit_scale(stage);
        let cur = self.effective_zoom(stage);
        if !self.fit_mode && (cur - fit).abs() > 0.05 {
            self.reset_fit();
        } else {
            let target = if fit < 0.92 { 1.0 } else { 2.0 };
            let factor = target / cur.max(0.01);
            self.zoom_by(factor, Some(anchor));
        }
    }

    /// 顺时针旋转 `delta_quarters` 个 90°（负值表示逆时针）并重建旋转像素缓存。
    ///
    /// 参数:
    /// - `delta_quarters`: 旋转 90° 步数（如 `1` 为顺时针 90°，`-1` 为逆时针 90°）
    pub(crate) fn rotate_quarters(&mut self, delta_quarters: i8) {
        let next = (self.rotation_quarters as i16 + i16::from(delta_quarters)).rem_euclid(4) as u8;
        if next == self.rotation_quarters {
            return;
        }
        self.rotation_quarters = next;
        self.rotated = if next == 0 {
            Arc::clone(&self.source)
        } else {
            Arc::new(rotate_rgba_quarters(&self.source, next))
        };
        self.scaled_cache = None;
        if self.fit_mode {
            self.pan = (0.0, 0.0);
        } else {
            self.clamp_pan();
        }
    }

    /// 按拖拽偏移量平移图片并执行画布边界约束。
    ///
    /// 参数:
    /// - `start_pan`: 按下瞬间记录的起始偏移
    /// - `dx`: 指针相对按下点的水平位移
    /// - `dy`: 指针相对按下点的垂直位移
    pub(crate) fn set_pan_from_drag(&mut self, start_pan: (f32, f32), dx: f32, dy: f32) {
        self.pan = (start_pan.0 + dx, start_pan.1 + dy);
        self.clamp_pan();
    }

    /// 键盘方向键微调平移。
    pub(crate) fn nudge_pan(&mut self, dx: f32, dy: f32) {
        self.pan.0 += dx;
        self.pan.1 += dy;
        self.clamp_pan();
    }
}

/// 【图片查看器】【无损 90° 像素旋转】将 RGBA8 位图按顺时针 `quarters * 90°` 精确旋转。
///
/// 参数:
/// - `src`: 源 RGBA8 位图
/// - `quarters`: 顺时针 90° 步数（`0..=3`）
///
/// 返回:
/// - 旋转后的新 `Pixels` 位图
pub(crate) fn rotate_rgba_quarters(src: &Pixels, quarters: u8) -> Pixels {
    let w = src.width as usize;
    let h = src.height as usize;
    if w == 0 || h == 0 || quarters.is_multiple_of(4) {
        return src.clone();
    }
    let src_px = &src.rgba;
    match quarters % 4 {
        1 => {
            // 1. 顺时针 90°：(x, y) -> (h - 1 - y, x)
            let mut out = vec![0u8; src_px.len()];
            let dst_w = h;
            for y in 0..h {
                let dst_x = h - 1 - y;
                for x in 0..w {
                    let s = (y * w + x) * 4;
                    let d = (x * dst_w + dst_x) * 4;
                    out[d..d + 4].copy_from_slice(&src_px[s..s + 4]);
                }
            }
            Pixels {
                width: src.height,
                height: src.width,
                rgba: out,
            }
        }
        2 => {
            // 2. 旋转 180°：(x, y) -> (w - 1 - x, h - 1 - y)
            let mut out = vec![0u8; src_px.len()];
            let total = w * h;
            for i in 0..total {
                let s = i * 4;
                let d = (total - 1 - i) * 4;
                out[d..d + 4].copy_from_slice(&src_px[s..s + 4]);
            }
            Pixels {
                width: src.width,
                height: src.height,
                rgba: out,
            }
        }
        _ => {
            // 3. 顺时针 270°（逆时针 90°）：(x, y) -> (y, w - 1 - x)
            let mut out = vec![0u8; src_px.len()];
            let dst_w = h;
            for y in 0..h {
                for x in 0..w {
                    let dst_y = w - 1 - x;
                    let s = (y * w + x) * 4;
                    let d = (dst_y * dst_w + y) * 4;
                    out[d..d + 4].copy_from_slice(&src_px[s..s + 4]);
                }
            }
            Pixels {
                width: src.height,
                height: src.width,
                rgba: out,
            }
        }
    }
}

/// 从本地文件路径或 Base64 载荷解码完整 RGBA 位图（优先读取本地原文件）。
fn decode_viewer_pixels(path: Option<&str>, base64_data: Option<&str>) -> Result<Pixels, String> {
    if let Some(p) = path.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(px) = winc_preview::image::load_full(Path::new(p))
    {
        return Ok(px);
    }
    if let Some(b64) = base64_data.map(str::trim).filter(|s| !s.is_empty()) {
        let bytes = winc_agent::decode_base64(b64)
            .ok_or_else(|| "图片 Base64 数据无效，无法解码预览".to_owned())?;
        return winc_preview::image::decode_bytes(&bytes)
            .map_err(|e| format!("图片解码失败：{e}"));
    }
    Err("无法加载图片：原文件不存在且缺少图像数据".to_owned())
}

impl App {
    /// 【图片查看器】【打开内置看图浮层】解码并展示原图，支持拖动、缩放与旋转。
    ///
    /// 参数:
    /// - `label`: 展示标题
    /// - `path`: 可选磁盘文件路径
    /// - `mime_type`: 可选 MIME 类型
    /// - `base64_data`: 可选 Base64 载荷
    pub(super) fn open_builtin_image_viewer(
        &mut self,
        label: &str,
        path: Option<&str>,
        mime_type: Option<&str>,
        base64_data: Option<&str>,
    ) {
        match decode_viewer_pixels(path, base64_data) {
            Ok(pixels) => {
                let source_path = path
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
                let title = if label.trim().is_empty() {
                    source_path
                        .as_deref()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or("图片预览")
                        .to_owned()
                } else {
                    label.trim().to_owned()
                };
                self.agent.modal = Some(AgentModal::ImageViewer(ImageViewerState::new(
                    title,
                    source_path,
                    mime_type.map(str::to_owned),
                    base64_data.map(str::to_owned),
                    pixels,
                )));
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.request_redraw();
            }
            Err(err) => {
                self.agent.push_toast(err, true);
                self.request_redraw();
            }
        }
    }

    /// 处理图片查看器内的全部鼠标按下/按钮点击交互。
    ///
    /// 参数:
    /// - `action`: 命中的查看器控件动作
    /// - `x`: 点击窗口横坐标
    /// - `y`: 点击窗口纵坐标
    pub(crate) fn handle_agent_image_viewer_hit(
        &mut self,
        action: ImageViewerHit,
        x: f32,
        y: f32,
    ) {
        match action {
            ImageViewerHit::Stage => {
                let clicks = self.click_count(x, y);
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    if clicks >= 2 {
                        st.toggle_double_click_zoom((x, y));
                    } else {
                        self.pointer.drag = Drag::AgentImagePan {
                            anchor: (x, y),
                            start_pan: st.pan,
                        };
                    }
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.request_redraw();
            }
            ImageViewerHit::ZoomOut => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.zoom_by(1.0 / BUTTON_ZOOM_STEP, None);
                }
                self.request_redraw();
            }
            ImageViewerHit::ZoomIn => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.zoom_by(BUTTON_ZOOM_STEP, None);
                }
                self.request_redraw();
            }
            ImageViewerHit::ResetFit => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.reset_fit();
                }
                self.request_redraw();
            }
            ImageViewerHit::ActualSize => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.set_actual_size();
                }
                self.request_redraw();
            }
            ImageViewerHit::RotateLeft => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.rotate_quarters(-1);
                }
                self.request_redraw();
            }
            ImageViewerHit::RotateRight => {
                if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
                    st.rotate_quarters(1);
                }
                self.request_redraw();
            }
            ImageViewerHit::OpenExternal => {
                let info = match &self.agent.modal {
                    Some(AgentModal::ImageViewer(st)) => (
                        st.label.clone(),
                        st.source_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                        st.mime_type.clone(),
                        st.base64_data.clone(),
                    ),
                    _ => return,
                };
                match materialize_image_for_view(
                    info.1.as_deref(),
                    info.2.as_deref(),
                    info.3.as_deref(),
                ) {
                    Ok(resolved) => {
                        #[cfg(not(test))]
                        if let Err(err) = crate::system::open_with_default_app(&resolved) {
                            self.agent
                                .push_toast(format!("无法启动系统看图器：{err}"), true);
                            self.request_redraw();
                            return;
                        }
                        self.agent.push_toast(
                            format!("已用系统看图器打开 {}（{}）", info.0, resolved.display()),
                            false,
                        );
                    }
                    Err(err) => self.agent.push_toast(err, true),
                }
                self.request_redraw();
            }
        }
    }

    /// 鼠标拖动过程中实时更新图片平移偏移。
    ///
    /// 参数:
    /// - `x`: 当前指针横坐标
    /// - `y`: 当前指针纵坐标
    /// - `anchor`: 按下瞬间的指针坐标
    /// - `start_pan`: 按下瞬间记录的起始偏移
    pub(in crate::app) fn drag_agent_image_pan(
        &mut self,
        x: f32,
        y: f32,
        anchor: (f32, f32),
        start_pan: (f32, f32),
    ) {
        if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
            st.set_pan_from_drag(start_pan, x - anchor.0, y - anchor.1);
            self.request_redraw();
        }
    }

    /// 滚轮在图片查看器内触发以光标为中心的平滑缩放。
    ///
    /// 参数:
    /// - `origin`: 指针逻辑坐标 `(x, y)`
    /// - `dy`: 归一化后的纵向滚轮像素量（正值放大、负值缩小）
    pub(crate) fn wheel_agent_image_viewer(&mut self, origin: (f32, f32), dy: f32) {
        if let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal {
            let steps = (dy / 120.0).clamp(-3.0, 3.0);
            let factor = WHEEL_ZOOM_BASE.powf(steps);
            st.zoom_by(factor, Some(origin));
            self.request_redraw();
        }
    }

    /// 处理图片查看器打开期间的快捷按键（缩放、旋转、复位与方向键平移）。
    ///
    /// 参数:
    /// - `key`: 逻辑按键
    /// - `base`: 忽略修饰键的小写基础字符
    /// - `shift`: 是否按下 Shift
    ///
    /// 返回:
    /// - 已被图片查看器消费时返回 `true`
    pub(crate) fn handle_agent_image_viewer_key(
        &mut self,
        key: &winit::keyboard::Key,
        base: &str,
        shift: bool,
    ) -> bool {
        use winit::keyboard::{Key, NamedKey};
        let Some(AgentModal::ImageViewer(st)) = &mut self.agent.modal else {
            return false;
        };
        let pan_step = 40.0;
        match key {
            Key::Named(NamedKey::ArrowLeft) => st.nudge_pan(pan_step, 0.0),
            Key::Named(NamedKey::ArrowRight) => st.nudge_pan(-pan_step, 0.0),
            Key::Named(NamedKey::ArrowUp) => st.nudge_pan(0.0, pan_step),
            Key::Named(NamedKey::ArrowDown) => st.nudge_pan(0.0, -pan_step),
            _ => match base {
                "+" | "=" => st.zoom_by(BUTTON_ZOOM_STEP, None),
                "-" | "_" => st.zoom_by(1.0 / BUTTON_ZOOM_STEP, None),
                "0" => st.reset_fit(),
                "1" => st.set_actual_size(),
                "r" if shift => st.rotate_quarters(-1),
                "r" | "]" => st.rotate_quarters(1),
                "[" => st.rotate_quarters(-1),
                _ => return false,
            },
        }
        self.request_redraw();
        true
    }
}
