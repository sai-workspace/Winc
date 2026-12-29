//! 【Winc Agent】【动态模型与供应商图标共享缓存】维护来自 `models.dev` 的单色 SVG 文本缓存、
//! 跨视图 `logo_id` 去重/在途合并、主题色 `currentColor` 动态着色与 `HiDPI` 位图光栅化，
//! 供输入台模型按钮、模型选择浮层、供应商面板及侧栏内置产品图标复用。

use std::collections::{HashMap, HashSet};

use cpui_render::Color;
use winc_agent::ModelLogoFetchResult;
#[cfg(test)]
use winc_agent::model_logos::{model_logo_query_key, provider_logo_query_key};
use winc_preview::image::Pixels;

/// 光栅化位图内存缓存条目上限（超出时清理重建，避免主题/DPI 反复切换积累内存）。
const MAX_RASTER_CACHE_ENTRIES: usize = 128;

/// 【模型图标】【位图索引】本地产品标识不参与供应商查询，也不受同名下载结果的刷新影响。
#[derive(Clone, PartialEq, Eq, Hash)]
enum RasterId {
    Remote(String),
    Embedded(&'static str),
}

/// 单个查询键对应的加载状态（实际 SVG 统一按规范 `logo_id` 存储在共享池中）。
#[derive(Debug, Clone)]
enum QueryState {
    /// 已派发后台异步拉取，等待 `AgentHostEvent::ModelLogoFetched` 回调
    Fetching { primary_candidate: Option<String> },
    /// 已绑定到共享池中的规范 `logo_id`
    Ready(String),
    /// 本次运行期未能获取（离线或目录未收录），避免逐帧重复发起请求
    Unavailable,
}

/// 挂在 [`crate::app::agent::AgentState`] 上的动态模型/供应商图标内存与光栅化共享缓存。
#[derive(Default)]
pub(crate) struct ModelLogoCache {
    /// 按规范 `logo_id` 共享存储的原始 SVG 文本（供输入台、模型浮层与供应商面板零重复复用）
    svgs_by_logo_id: HashMap<String, String>,
    /// 正在后台下载中的规范首候选 `logo_id`，防止同品牌多行同时触发重复 HTTP 请求
    in_flight_logo_ids: HashSet<String>,
    /// 按 `query_key` 索引的解析状态表
    queries: HashMap<String, QueryState>,
    /// 按 `(logo_id, 物理像素边长, 着色 RGBA u32)` 索引的非预乘 RGBA 光栅化缓存
    rasters: HashMap<(RasterId, u32, u32), Pixels>,
}

impl ModelLogoCache {
    /// 判断指定查询键是否已登记（包含加载中、已就绪或不可用态）。
    pub(crate) fn contains_query(&self, query_key: &str) -> bool {
        self.queries.contains_key(query_key)
    }

    /// 判断候选首图标是否正处于在途下载状态，避免同品牌多条模型并发重复下载。
    pub(crate) fn is_candidate_in_flight(&self, logo_id: &str) -> bool {
        self.in_flight_logo_ids.contains(logo_id)
    }

    /// 检查候选 `logo_id` 列表中是否已有任意一项命中内存共享 SVG 池；若命中立即绑定并返回。
    pub(crate) fn bind_from_shared_pool(
        &mut self,
        query_key: &str,
        candidates: &[String],
    ) -> Option<String> {
        for cand in candidates {
            if self.svgs_by_logo_id.contains_key(cand) {
                self.queries
                    .insert(query_key.to_owned(), QueryState::Ready(cand.clone()));
                return Some(cand.clone());
            }
        }
        None
    }

    /// 登记指定查询键为后台拉取中，并记录在途首候选 `logo_id`。
    pub(crate) fn mark_fetching(&mut self, query_key: String, primary_candidate: Option<String>) {
        if let Some(ref cid) = primary_candidate {
            self.in_flight_logo_ids.insert(cid.clone());
        }
        self.queries
            .insert(query_key, QueryState::Fetching { primary_candidate });
    }

    /// 登记共享同品牌候选的查询键为等待在途拉取完成（不重复发请求，也彻底避免每帧重读磁盘）。
    pub(crate) fn mark_waiting_in_flight(
        &mut self,
        query_key: String,
        primary_candidate: Option<String>,
    ) {
        self.queries
            .insert(query_key, QueryState::Fetching { primary_candidate });
    }

    /// 登记指定查询键为不可用（离线或未命中），并同步释放共享同一首候选的等待查询。
    pub(crate) fn mark_unavailable(&mut self, query_key: String) {
        let primary = match self.queries.get(&query_key) {
            Some(QueryState::Fetching {
                primary_candidate: Some(cid),
            }) => Some(cid.clone()),
            _ => None,
        };
        if let Some(ref cid) = primary {
            self.in_flight_logo_ids.remove(cid);
            for state in self.queries.values_mut() {
                if matches!(state, QueryState::Fetching { primary_candidate: Some(c) } if c == cid) {
                    *state = QueryState::Unavailable;
                }
            }
        }
        self.queries.insert(query_key, QueryState::Unavailable);
    }

    /// 直接写入已获取的 SVG 图标至共享池并绑定当前查询键及共享该候选的等待查询。
    pub(crate) fn insert_ready(&mut self, query_key: String, fetched: ModelLogoFetchResult) {
        let primary = match self.queries.get(&query_key) {
            Some(QueryState::Fetching {
                primary_candidate: Some(cid),
            }) => Some(cid.clone()),
            _ => None,
        };
        if let Some(ref cid) = primary {
            self.in_flight_logo_ids.remove(cid);
        }
        self.in_flight_logo_ids.remove(&fetched.logo_id);
        let ready_id = fetched.logo_id.clone();
        self.svgs_by_logo_id.insert(ready_id.clone(), fetched.svg);
        for state in self.queries.values_mut() {
            if let QueryState::Fetching {
                primary_candidate: Some(c),
            } = state
                && (c == &ready_id || primary.as_deref() == Some(c.as_str()))
            {
                *state = QueryState::Ready(ready_id.clone());
            }
        }
        self.queries
            .insert(query_key, QueryState::Ready(ready_id));
    }

    /// 零 SVG 克隆快路径：直接按查询键与候选列表命中已光栅化的像素缓存，仅在首次缺省时读取 SVG 现画。
    pub(crate) fn raster_for_query(
        &mut self,
        query_key: &str,
        candidates: &[String],
        px_size: u32,
        color: Color,
    ) -> Option<&Pixels> {
        let logo_id = if let Some(QueryState::Ready(id)) = self.queries.get(query_key)
            && self.svgs_by_logo_id.contains_key(id)
        {
            id.clone()
        } else {
            candidates
                .iter()
                .find(|cand| self.svgs_by_logo_id.contains_key(cand.as_str()))?
                .clone()
        };
        self.raster(RasterId::Remote(logo_id), None, px_size, color)
    }

    /// 【模型图标】【内置图标】按静态标识 id、物理边长 `px_size` 和主题色 color 返回 svg 的缓存位图，解析失败返回空。
    pub(crate) fn raster_for_embedded(
        &mut self,
        id: &'static str,
        svg: &'static str,
        px_size: u32,
        color: Color,
    ) -> Option<&Pixels> {
        self.raster(RasterId::Embedded(id), Some(svg), px_size, color)
    }

    /// 【模型图标】【缓存位图】按来源 id、物理边长 `px_size` 和颜色 color 复用位图，缺失时从内置 svg 或共享池绘制并返回结果。
    fn raster(
        &mut self,
        id: RasterId,
        svg: Option<&str>,
        px_size: u32,
        color: Color,
    ) -> Option<&Pixels> {
        let cache_key = (id, px_size, color_rgba_key(color));
        if !self.rasters.contains_key(&cache_key) {
            let svg = match &cache_key.0 {
                RasterId::Embedded(_) => svg?,
                RasterId::Remote(id) => self.svgs_by_logo_id.get(id)?,
            };
            let pixels = rasterize_tinted_svg(svg, px_size, color)?;
            if self.rasters.len() >= MAX_RASTER_CACHE_ENTRIES {
                self.rasters.clear();
            }
            self.rasters.insert(cache_key.clone(), pixels);
        }
        self.rasters.get(&cache_key)
    }

    /// 供测试读取指定查询键已就绪的 `(logo_id, svg)` 副本（生产渲染路径直接走 `raster_for_query` 零拷贝）。
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn ready_svg(&self, query_key: &str, candidates: &[String]) -> Option<(String, String)> {
        if let Some(QueryState::Ready(logo_id)) = self.queries.get(query_key)
            && let Some(svg) = self.svgs_by_logo_id.get(logo_id)
        {
            return Some((logo_id.clone(), svg.clone()));
        }
        for cand in candidates {
            if let Some(svg) = self.svgs_by_logo_id.get(cand) {
                return Some((cand.clone(), svg.clone()));
            }
        }
        None
    }

    /// 【模型图标】【接收后台回传】写入 `models.dev` 异步获取结果，释放同品牌在途占位并刷新缓存。
    ///
    /// 参数:
    /// - `query_key`: 发起请求时的规范化查询键
    /// - `result`: 拉取结果（成功为 `Some`，未命中/离线为 `None`）
    pub(crate) fn on_fetched(&mut self, query_key: String, result: Option<ModelLogoFetchResult>) {
        match result {
            Some(fetched) if !fetched.svg.trim().is_empty() => {
                self.rasters.retain(
                    |(id, _, _), _| !matches!(id, RasterId::Remote(key) if key == &fetched.logo_id),
                );
                self.insert_ready(query_key, fetched);
            }
            _ => {
                self.mark_unavailable(query_key);
            }
        }
    }

    /// 供测试离线注入指定模型的 SVG 图标，不依赖真实网络或用户磁盘缓存。
    #[cfg(test)]
    pub(crate) fn inject_svg_for_test(
        &mut self,
        raw_model_id: &str,
        display_name: &str,
        backend_id: &str,
        logo_id: &str,
        svg: &str,
    ) {
        let key = model_logo_query_key(raw_model_id, display_name, backend_id);
        self.insert_ready(
            key,
            ModelLogoFetchResult {
                logo_id: logo_id.to_owned(),
                svg: svg.to_owned(),
            },
        );
    }

    /// 供测试离线注入指定供应商的 SVG 图标。
    #[cfg(test)]
    pub(crate) fn inject_provider_svg_for_test(
        &mut self,
        provider_id: &str,
        base_url: &str,
        logo_id: &str,
        svg: &str,
    ) {
        let key = provider_logo_query_key(provider_id, base_url);
        self.insert_ready(
            key,
            ModelLogoFetchResult {
                logo_id: logo_id.to_owned(),
                svg: svg.to_owned(),
            },
        );
    }
}

/// 将单色 SVG 中的 `currentColor` 替换为指定主题色并用 `winc-preview::svg` 光栅化为非预乘 RGBA。
///
/// 参数:
/// - `svg`: 原始 SVG 文档文本
/// - `px_size`: 目标物理像素边长
/// - `color`: 目标主题前景色
///
/// 返回:
/// - 光栅化成功且包含可见像素时返回 `Some(Pixels)`，否则返回 `None`
pub(crate) fn rasterize_tinted_svg(svg: &str, px_size: u32, color: Color) -> Option<Pixels> {
    let tinted = apply_svg_current_color(svg, color);
    let picture = winc_preview::svg::load(&tinted, None, None).ok()?;
    let mut pixels = picture.render(px_size, px_size);

    // 若主题色携带额外透明度，按比例缩放各像素 Alpha 通道
    let alpha_scale = color.a.clamp(0.0, 1.0);
    if alpha_scale < 0.999 {
        for px in pixels.rgba.as_chunks_mut::<4>().0 {
            px[3] = (f32::from(px[3]) * alpha_scale).round().clamp(0.0, 255.0) as u8;
        }
    }

    // 校验存在可见覆盖像素，防止异常空图覆盖默认图标
    let has_visible = pixels.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0);
    has_visible.then_some(pixels)
}

/// 将 SVG 文本中的 `currentColor`（大小写不敏感）替换为十六进制 `#RRGGBB` 颜色串。
fn apply_svg_current_color(svg: &str, color: Color) -> String {
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        channel_u8(color.r),
        channel_u8(color.g),
        channel_u8(color.b)
    );
    let needle = "currentcolor";
    let lower = svg.to_ascii_lowercase();
    if !lower.contains(needle) {
        // 兼容少数未声明 fill 且依赖默认黑色填充的极简 SVG：在根标签注入主题前景色
        if !lower.contains("fill=")
            && let Some(pos) = lower.find("<svg")
        {
            let insert_at = pos + 4;
            let mut patched = String::with_capacity(svg.len() + 18);
            patched.push_str(&svg[..insert_at]);
            patched.push_str(" fill=\"");
            patched.push_str(&hex);
            patched.push('"');
            patched.push_str(&svg[insert_at..]);
            return patched;
        }
        return svg.to_owned();
    }

    let mut out = String::with_capacity(svg.len());
    let mut cursor = 0;
    while let Some(rel) = lower[cursor..].find(needle) {
        let start = cursor + rel;
        out.push_str(&svg[cursor..start]);
        out.push_str(&hex);
        cursor = start + needle.len();
    }
    out.push_str(&svg[cursor..]);
    out
}

/// 将 `0.0..=1.0` 浮点颜色分量量化为 `0..=255` 字节。
fn channel_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// 将 `Color` 打包为稳定的 32 位 RGBA 缓存键。
fn color_rgba_key(c: Color) -> u32 {
    u32::from_be_bytes([
        channel_u8(c.r),
        channel_u8(c.g),
        channel_u8(c.b),
        channel_u8(c.a),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DEEPSEEK_SVG: &str = r#"<svg width="24" height="24" viewBox="0 0 40 40" xmlns="http://www.w3.org/2000/svg"><path d="M8 20C8 13.37 13.37 8 20 8C26.63 8 32 13.37 32 20C32 26.63 26.63 32 20 32C13.37 32 8 26.63 8 20Z" fill="currentColor"/></svg>"#;

    #[test]
    fn rasterizes_current_color_svg_with_theme_tint() {
        let tint = Color {
            r: 0.2,
            g: 0.6,
            b: 0.9,
            a: 1.0,
        };
        let px = rasterize_tinted_svg(SAMPLE_DEEPSEEK_SVG, 24, tint)
            .expect("带 currentColor 的 SVG 应成功光栅化");
        assert_eq!(px.width, 24);
        assert_eq!(px.height, 24);
        let center_off = ((12 * 24) + 12) * 4;
        assert!(px.rgba[center_off + 3] > 200, "中心像素应不透明");
        assert!(
            px.rgba[center_off + 2] > px.rgba[center_off],
            "蓝色通道应按主题色着色高于红色通道"
        );
    }

    /// 【模型图标】【缓存隔离】无参数，验证同名供应商刷新只清理远程位图，保留内置产品图标，无返回值。
    #[test]
    fn embedded_logo_survives_same_name_provider_refresh() {
        let mut cache = ModelLogoCache::default();
        let tint = Color::hex(0x3574F0);
        let svg = include_str!("../../../assets/acp-icons/opencode.svg");
        // 1. 【模型图标】【内置缓存】内置资源不参与远程供应商候选匹配
        let embedded = cache
            .raster_for_embedded("opencode", svg, 28, tint)
            .unwrap()
            .rgba
            .clone();
        assert!(
            cache
                .raster_for_query("provider", &["opencode".into()], 28, tint)
                .is_none()
        );
        // 2. 【模型图标】【远程刷新】为同名供应商注入另一种图形，检查更新前后缓存内容
        let result = || ModelLogoFetchResult {
            logo_id: "opencode".into(),
            svg: SAMPLE_DEEPSEEK_SVG.into(),
        };
        cache.on_fetched("provider".into(), Some(result()));
        let remote = cache.raster_for_query("provider", &[], 28, tint).unwrap();
        assert!(remote.rgba != embedded);
        assert_eq!(cache.rasters.len(), 2);
        cache.on_fetched("provider".into(), Some(result()));
        assert_eq!(cache.rasters.len(), 1);
        let retained = cache
            .raster_for_embedded("opencode", svg, 28, tint)
            .unwrap();
        assert!(retained.rgba == embedded);
        assert_eq!(cache.rasters.len(), 1);
    }

    #[test]
    fn shared_pool_reuses_svg_and_rasters_across_model_and_provider_views() {
        let mut cache = ModelLogoCache::default();
        cache.inject_svg_for_test(
            "workbuddy/deepseek-v4.1-flash",
            "DeepSeek V4.1 Flash 1017",
            "builtin",
            "deepseek",
            SAMPLE_DEEPSEEK_SVG,
        );

        // 供应商面板与另一款 DeepSeek 模型可直接命中共享池，无需重新请求
        let prov_key = provider_logo_query_key("deepseek", "https://api.deepseek.com/v1");
        let cands = vec!["deepseek".to_owned()];
        assert_eq!(
            cache.bind_from_shared_pool(&prov_key, &cands).as_deref(),
            Some("deepseek")
        );

        let tint = Color {
            r: 0.85,
            g: 0.85,
            b: 0.88,
            a: 1.0,
        };
        assert!(
            cache
                .raster_for_query(&prov_key, &cands, 28, tint)
                .is_some()
        );
        assert_eq!(cache.rasters.len(), 1);
        let model_key = model_logo_query_key(
            "workbuddy/deepseek-v4.1-flash",
            "DeepSeek V4.1 Flash 1017",
            "builtin",
        );
        assert!(cache.raster_for_query(&model_key, &[], 28, tint).is_some());
        assert_eq!(cache.rasters.len(), 1);
    }
}
