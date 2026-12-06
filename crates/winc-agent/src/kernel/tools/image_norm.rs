//! 【内置内核】【多模态图片安全规范化】为发往各 LLM 视觉接口的图片执行分辨率、像素量与体积收敛，
//! 防止超长移动端全页截图（如 1170×9990）触发上游 400 `invalid_request_error` 并污染整条会话历史。

use winc_preview::image::{Pixels, Source, load_bytes};

/// 发往上游模型接口的单边最大像素上限（兼容 Anthropic 多图 2000px、OpenAI 2048px 与 DeepSeek 4096px 限制）。
pub const MAX_LLM_IMAGE_EDGE: u32 = 2000;
/// 发往上游模型接口的单张最大像素总量（约 2.4 MP，兼顾清晰度与 Token/网关安全）。
pub const MAX_LLM_IMAGE_PIXELS: u64 = 2_400_000;
/// 编码后单张图片的目标体积上限（1.5 MiB 原始字节，对应约 2.0 MiB Base64）。
pub const MAX_LLM_IMAGE_BYTES: usize = 1_500_000;

/// 图片规范化结果（保留原图与目标尺寸元数据，便于向模型和用户透明汇报缩放信息）。
#[derive(Debug, Clone)]
pub struct NormalizedImage {
    /// 最终发送的 MIME 类型（重编码时统一为 `image/png`）。
    pub mime_type: String,
    /// 最终待 Base64 编码的图像字节。
    pub bytes: Vec<u8>,
    /// 原始解码像素尺寸 `(width, height)`。
    pub orig_dims: Option<(u32, u32)>,
    /// 规范化后像素尺寸 `(width, height)`。
    pub final_dims: Option<(u32, u32)>,
    /// 是否实际执行了降采样或重编码。
    pub resized: bool,
}

/// 将任意常见栅格图片规范化为各主流视觉模型安全接受的尺寸与体积。
///
/// 参数:
/// - `raw_bytes`: 原始图片文件或剪贴板字节
/// - `orig_mime`: 原始 MIME 类型（如 `image/png`、`image/jpeg`）
///
/// 返回:
/// - 规范化后的 [`NormalizedImage`]；若原图已在安全边界内则零拷贝原样返回
pub fn normalize_image_for_llm(raw_bytes: &[u8], orig_mime: &str) -> NormalizedImage {
    let fallback = || NormalizedImage {
        mime_type: orig_mime.to_string(),
        bytes: raw_bytes.to_vec(),
        orig_dims: None,
        final_dims: None,
        resized: false,
    };

    // 1. 复用无 GUI 依赖的 winc-preview 流式解码并取得原始宽高与栅格像素
    let Ok(pic) = load_bytes(raw_bytes) else {
        return fallback();
    };
    let orig_dims = (pic.width, pic.height);
    let Source::Raster(pixels) = pic.source else {
        return fallback();
    };

    // 2. 原图在单边上限、总像素与字节上限之内时直接放行，避免无谓重编码
    let orig_pixels = u64::from(orig_dims.0) * u64::from(orig_dims.1);
    if orig_dims.0 <= MAX_LLM_IMAGE_EDGE
        && orig_dims.1 <= MAX_LLM_IMAGE_EDGE
        && orig_pixels <= MAX_LLM_IMAGE_PIXELS
        && raw_bytes.len() <= MAX_LLM_IMAGE_BYTES
    {
        return NormalizedImage {
            mime_type: orig_mime.to_string(),
            bytes: raw_bytes.to_vec(),
            orig_dims: Some(orig_dims),
            final_dims: Some(orig_dims),
            resized: false,
        };
    }

    // 3. 计算同时满足长边 <= 2000px 与像素总量 <= 2.4MP 的等比目标尺寸
    let (mut target_w, mut target_h) = compute_safe_target(orig_dims.0, orig_dims.1);

    // 4. 等比双线性降采样并编码为紧凑 PNG；若重编码后仍超字节上限则按 0.75 倍迭代收敛
    for _ in 0..4 {
        let scaled = if pixels.width != target_w || pixels.height != target_h {
            pixels.bilinear_region((target_w, target_h), [0, 0, target_w, target_h])
        } else {
            pixels.clone()
        };
        let Ok(encoded) = encode_png(&scaled, pic.transparent) else {
            return fallback();
        };
        if encoded.len() <= MAX_LLM_IMAGE_BYTES || target_w.max(target_h) <= 640 {
            return NormalizedImage {
                mime_type: "image/png".to_string(),
                bytes: encoded,
                orig_dims: Some(orig_dims),
                final_dims: Some((target_w, target_h)),
                resized: true,
            };
        }
        target_w = ((target_w as f32 * 0.75).round() as u32).max(1);
        target_h = ((target_h as f32 * 0.75).round() as u32).max(1);
    }

    fallback()
}

/// 根据单边上限与像素预算计算等比目标宽高。
///
/// 参数:
/// - `width`: 原始宽度
/// - `height`: 原始高度
///
/// 返回:
/// - 安全目标宽高 `(target_w, target_h)`
pub fn compute_safe_target(width: u32, height: u32) -> (u32, u32) {
    let w = width.max(1) as f64;
    let h = height.max(1) as f64;
    let edge_scale = (MAX_LLM_IMAGE_EDGE as f64 / w.max(h)).min(1.0);
    let area_scale = ((MAX_LLM_IMAGE_PIXELS as f64) / (w * h)).sqrt().min(1.0);
    let scale = edge_scale.min(area_scale);
    let tw = (w * scale).round().max(1.0) as u32;
    let th = (h * scale).round().max(1.0) as u32;
    (tw.min(MAX_LLM_IMAGE_EDGE), th.min(MAX_LLM_IMAGE_EDGE))
}

/// 将 `Pixels` 编码为紧凑 PNG 字节（不透明图像自动剔除 Alpha 通道缩小 25% 体积）。
fn encode_png(pixels: &Pixels, transparent: bool) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pixels.width, pixels.height);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    if transparent {
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&pixels.rgba)?;
    } else {
        encoder.set_color(png::ColorType::Rgb);
        let mut rgb = Vec::with_capacity(pixels.width as usize * pixels.height as usize * 3);
        for px in pixels.rgba.as_chunks::<4>().0 {
            rgb.extend_from_slice(&px[..3]);
        }
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_solid_png(w: u32, h: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().unwrap();
        let row = vec![0x44u8; w as usize * 3];
        let mut data = Vec::with_capacity(row.len() * h as usize);
        for _ in 0..h {
            data.extend_from_slice(&row);
        }
        writer.write_image_data(&data).unwrap();
        drop(writer);
        buf
    }

    #[test]
    fn keeps_normal_desktop_screenshot_untouched() {
        let png = make_solid_png(1440, 900);
        let norm = normalize_image_for_llm(&png, "image/png");
        assert!(!norm.resized);
        assert_eq!(norm.orig_dims, Some((1440, 900)));
        assert_eq!(norm.final_dims, Some((1440, 900)));
        assert_eq!(norm.bytes.len(), png.len());
    }

    #[test]
    fn downscales_ultra_tall_mobile_full_screenshot_safely() {
        let png = make_solid_png(1170, 9990);
        let norm = normalize_image_for_llm(&png, "image/png");
        assert!(norm.resized);
        assert_eq!(norm.orig_dims, Some((1170, 9990)));
        let (fw, fh) = norm.final_dims.expect("final dims");
        assert!(fw <= MAX_LLM_IMAGE_EDGE);
        assert!(fh <= MAX_LLM_IMAGE_EDGE);
        assert_eq!(fh, MAX_LLM_IMAGE_EDGE);
        assert!((220..=250).contains(&fw));
        assert!(norm.bytes.len() <= MAX_LLM_IMAGE_BYTES);
    }
}
