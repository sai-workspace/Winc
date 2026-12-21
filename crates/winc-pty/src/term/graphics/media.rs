//! 【终端】【图像输入】提取图像尺寸并限制本地文件读取范围。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::MAX_IMAGE_BYTES;

/// 从编码图片头读取像素宽高（支持 PNG / GIF / JPEG），避免在辅助进程引入图片解码库。
pub(super) fn image_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    png_dimensions(data)
        .or_else(|| gif_dimensions(data))
        .or_else(|| jpeg_dimensions(data))
}

pub(super) fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if data.len() < 24 || &data[..8] != SIG || &data[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(data[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn gif_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 10 || (&data[..6] != b"GIF87a" && &data[..6] != b"GIF89a") {
        return None;
    }
    let w = u32::from(u16::from_le_bytes(data[6..8].try_into().ok()?));
    let h = u32::from(u16::from_le_bytes(data[8..10].try_into().ok()?));
    (w > 0 && h > 0).then_some((w, h))
}

fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut i = 2;
    while i + 3 < data.len() {
        while i < data.len() && data[i] != 0xff {
            i += 1;
        }
        while i < data.len() && data[i] == 0xff {
            i += 1;
        }
        if i >= data.len() {
            break;
        }
        let marker = data[i];
        i += 1;
        if matches!(marker, 0xd8 | 0xd9 | 0x01 | 0xd0..=0xd7) {
            continue;
        }
        if i + 1 >= data.len() {
            break;
        }
        let len = usize::from(u16::from_be_bytes([data[i], data[i + 1]]));
        if len < 2 || i + len > data.len() {
            break;
        }
        // SOF0 / SOF1 / SOF2 帧头含宽高（大端 u16，位于段内偏移 5..9）。
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) && len >= 7 {
            let h = u32::from(u16::from_be_bytes([data[i + 3], data[i + 4]]));
            let w = u32::from(u16::from_be_bytes([data[i + 5], data[i + 6]]));
            return (w > 0 && h > 0).then_some((w, h));
        }
        i += len;
    }
    None
}

/// 解析 iTerm2 `width`/`height` 尺寸规格：纯数字为格/行，`px` 为像素，`%` 为终端宽/高百分比。
pub(super) fn parse_iterm2_dim(value: &str, cells_total: usize, cell_px: f64) -> Option<u16> {
    if value.is_empty() || value == "auto" {
        return None;
    }
    if let Some(px) = value.strip_suffix("px") {
        let px: f64 = px.parse().ok()?;
        if px <= 0.0 {
            return None;
        }
        return Some((px / cell_px).ceil().clamp(1.0, f64::from(u16::MAX)) as u16);
    }
    if let Some(pct) = value.strip_suffix('%') {
        let pct: f64 = pct.parse().ok()?;
        if pct <= 0.0 {
            return None;
        }
        return Some(
            ((cells_total as f64) * pct / 100.0)
                .ceil()
                .clamp(1.0, f64::from(u16::MAX)) as u16,
        );
    }
    let n: u16 = value.parse().ok()?;
    (n > 0).then_some(n)
}

/// 读取本地文件介质（`t=f`）或临时文件介质（`t=t`）的内容，读取成功后删除临时文件。
///
/// 所有读取失败都返回同一个错误，应答不透露本地路径是否存在及其类型。
pub(super) fn read_medium_file(
    path_bytes: &[u8],
    offset: u64,
    size: Option<usize>,
    temp: bool,
) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "EBADF:cannot read file";
    let text = std::str::from_utf8(path_bytes).map_err(|_| UNREADABLE)?;
    let path = if temp {
        temp_file(Path::new(text)).ok_or(UNREADABLE)?
    } else {
        PathBuf::from(text)
    };
    let meta = std::fs::metadata(&path).map_err(|_| UNREADABLE)?;
    if !meta.is_file() {
        return Err(UNREADABLE);
    }
    let mut file = File::open(&path).map_err(|_| UNREADABLE)?;
    if offset > 0 {
        file.seek(SeekFrom::Start(offset)).map_err(|_| UNREADABLE)?;
    }
    let limit = size.unwrap_or(MAX_IMAGE_BYTES).min(MAX_IMAGE_BYTES);
    let mut buf = Vec::new();
    file.take((limit + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| UNREADABLE)?;
    if buf.len() > MAX_IMAGE_BYTES {
        return Err(UNREADABLE);
    }
    if let Some(exact) = size {
        buf.truncate(exact);
    }
    if temp {
        let _ = std::fs::remove_file(&path);
    }
    Ok(buf)
}

/// 校验临时文件介质的路径，返回解析后的路径。
///
/// 只接受文件名包含 `tty-graphics-protocol`、本身不是链接、所在目录解析后位于系统临时目录
/// 之内的普通文件。路径中不得有 `.` 或 `..`。
#[allow(
    clippy::disallowed_methods,
    reason = "两边都用同一种解析结果比较，不需要去掉 Windows 的前缀"
)]
fn temp_file(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::CurDir | Component::ParentDir))
    {
        return None;
    }
    let name = path.file_name()?;
    if !name.to_str()?.contains("tty-graphics-protocol") {
        return None;
    }
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let dir = std::fs::canonicalize(path.parent()?).ok()?;
    let mut roots = vec![std::env::temp_dir()];
    if cfg!(unix) {
        roots.extend([PathBuf::from("/tmp"), PathBuf::from("/dev/shm")]);
    }
    let inside = roots
        .iter()
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .any(|root| dir.starts_with(root));
    inside.then(|| dir.join(name))
}
