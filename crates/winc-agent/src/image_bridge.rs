//! 【宿主桥接】【图片栅格解码注入】将 Winc 现有的 `winc-preview` 轻量纯 Rust 图像解码器
//! （PNG / JPEG / GIF / WebP / BMP）注册到 `sai-core`，避免引入重复图像解码依赖。

use sai_core::{DecodedRaster, set_raster_decoder};
use winc_preview::image::{Source, load_bytes};

/// 将 `winc-preview` 栅格解码器安装为 `sai-core` 的全局自定义解码器（幂等，仅首次生效）。
pub fn install() {
    set_raster_decoder(decode_with_winc_preview);
}

/// 通过 `winc-preview` 解码任意受支持的栅格图片为 RGBA8888 缓冲区。
///
/// 参数:
/// - `raw_bytes`: 原始图片字节流
///
/// 返回:
/// - 解码成功返回 [`DecodedRaster`]，非栅格（如 SVG）或非法数据返回 `None`
fn decode_with_winc_preview(raw_bytes: &[u8]) -> Option<DecodedRaster> {
    // 1. 复用无 GUI 依赖的 winc-preview 完成多格式图像解码
    let pic = load_bytes(raw_bytes).ok()?;
    let Source::Raster(pixels) = pic.source else {
        return None;
    };

    // 2. 校验宽高非零后按零拷贝所有权转交至 sai-core
    if pixels.width == 0 || pixels.height == 0 {
        return None;
    }
    Some(DecodedRaster {
        width: pixels.width,
        height: pixels.height,
        rgba: pixels.rgba,
        transparent: pic.transparent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize_image_for_llm;
    use sai_core::kernel::tools::image_norm::{MAX_LLM_IMAGE_BYTES, MAX_LLM_IMAGE_EDGE};

    fn make_solid_png(w: u32, h: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().expect("write png header");
        let row = vec![0x44u8; w as usize * 3];
        let mut data = Vec::with_capacity(row.len() * h as usize);
        for _ in 0..h {
            data.extend_from_slice(&row);
        }
        writer.write_image_data(&data).expect("write png data");
        drop(writer);
        buf
    }

    #[test]
    fn bridge_decodes_and_downscales_via_winc_preview() {
        install();
        let normal = make_solid_png(1440, 900);
        let norm_ok = normalize_image_for_llm(&normal, "image/png");
        assert!(!norm_ok.resized);
        assert_eq!(norm_ok.orig_dims, Some((1440, 900)));

        let tall = make_solid_png(1170, 9990);
        let norm_tall = normalize_image_for_llm(&tall, "image/png");
        assert!(norm_tall.resized);
        let (fw, fh) = norm_tall.final_dims.expect("final dims");
        assert!(fw <= MAX_LLM_IMAGE_EDGE);
        assert!(fh <= MAX_LLM_IMAGE_EDGE);
        assert!(norm_tall.bytes.len() <= MAX_LLM_IMAGE_BYTES);
    }
}
