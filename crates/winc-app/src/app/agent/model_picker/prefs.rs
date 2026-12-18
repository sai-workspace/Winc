//! 【Winc Agent】【模型列表偏好持久化】管理模型选择器的本地持久化状态：
//! - 全局分组偏好：`group_by_maker`（「按供应商 / 按厂商」）；
//! - 按后端隔离的显隐策略：`only_picked`（「只显示我勾选的模型」白名单模式）、
//!   `hidden`（黑名单隐藏列表）与 `picked`（白名单勾选列表）；
//! - 按后端隔离的自定义顺序：`custom_order`。
//!
//! 配置文件以标准 JSON 存储在与 `prefs.json` 同级的 `model_picker.json` 中，测试模式下跳过真实磁盘读写。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::{ModelEntry, ModelGroupBy};

/// 【模型列表偏好】【单后端配置】记录单个后端路由的模型显隐名单与自定义顺序。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BackendModelPrefs {
    /// 黑名单模式（`only_picked == false`）下被隐藏的模型完整 ID。
    pub(crate) hidden: Vec<String>,
    /// 白名单模式（`only_picked == true`）下显式勾选显示的模型完整 ID。
    pub(crate) picked: Vec<String>,
    /// 是否启用「只显示我勾选的模型」（白名单模式：新发现模型默认隐藏，直到手动勾选）。
    pub(crate) only_picked: bool,
    /// 用户在「排序」视图中拖拽保存的自定义模型顺序（完整模型 ID 列表）。
    pub(crate) custom_order: Vec<String>,
}

impl BackendModelPrefs {
    /// 判断指定模型在当前显隐策略下是否处于隐藏状态（当前生效模型始终不隐藏）。
    ///
    /// 参数:
    /// - `model_id`: 完整模型引用 ID
    /// - `is_active`: 是否为当前会话生效模型
    ///
    /// 返回:
    /// - `true` 表示当前模型处于隐藏状态
    pub(crate) fn is_hidden(&self, model_id: &str, is_active: bool) -> bool {
        if is_active {
            return false;
        }
        if self.only_picked {
            !self.picked.iter().any(|id| id == model_id)
        } else {
            self.hidden.iter().any(|id| id == model_id)
        }
    }

    /// 按当前可见集合同步写回 `hidden` 或 `picked`（对齐 Magpie 白/黑名单双模式）。
    ///
    /// 参数:
    /// - `items`: 全量模型列表
    /// - `hidden_set`: 当前被判定为隐藏的模型 ID 集合
    pub(crate) fn sync_visibility(&mut self, items: &[ModelEntry], hidden_set: &HashSet<String>) {
        if self.only_picked {
            self.picked = items
                .iter()
                .filter(|m| m.active || !hidden_set.contains(&m.id))
                .map(|m| m.id.clone())
                .collect();
        } else {
            self.hidden = items
                .iter()
                .filter(|m| !m.active && hidden_set.contains(&m.id))
                .map(|m| m.id.clone())
                .collect();
        }
    }

    /// 切换「只显示我勾选的模型」模式，同时保持当前已显示模型集合不变（仅影响后续新增模型策略）。
    ///
    /// 参数:
    /// - `only_picked`: 目标开关状态
    /// - `items`: 当前全量模型列表
    /// - `hidden_set`: 当前隐藏模型 ID 集合
    #[cfg(test)]
    pub(crate) fn set_only_picked(
        &mut self,
        only_picked: bool,
        items: &[ModelEntry],
        hidden_set: &HashSet<String>,
    ) {
        self.only_picked = only_picked;
        self.sync_visibility(items, hidden_set);
    }

    fn to_json(&self) -> Value {
        let mut obj = Map::new();
        if !self.hidden.is_empty() {
            obj.insert("hidden".into(), strings_to_json(&self.hidden));
        }
        if !self.picked.is_empty() {
            obj.insert("picked".into(), strings_to_json(&self.picked));
        }
        if self.only_picked {
            obj.insert("only_picked".into(), Value::Bool(true));
        }
        if !self.custom_order.is_empty() {
            obj.insert("custom_order".into(), strings_to_json(&self.custom_order));
        }
        Value::Object(obj)
    }

    fn from_json(val: &Value) -> Self {
        Self {
            hidden: json_to_strings(val.get("hidden")),
            picked: json_to_strings(val.get("picked")),
            only_picked: val
                .get("only_picked")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            custom_order: json_to_strings(val.get("custom_order")),
        }
    }
}

/// 【模型列表偏好】【根配置】持久化写入 `model_picker.json` 的全局偏好。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ModelPickerPrefs {
    /// 是否默认按厂商分组（`false` 为按供应商，`true` 为按厂商）。
    pub(crate) group_by_maker: bool,
    /// 按规范后端标识（如 `builtin`、`codex`、`claude`）隔离的模型显隐与排序偏好。
    pub(crate) backends: HashMap<String, BackendModelPrefs>,
}

impl ModelPickerPrefs {
    /// 返回持久化的分组方式枚举。
    ///
    /// 返回:
    /// - [`ModelGroupBy::Maker`] 或 [`ModelGroupBy::Provider`]
    pub(crate) fn group_by(&self) -> ModelGroupBy {
        if self.group_by_maker {
            ModelGroupBy::Maker
        } else {
            ModelGroupBy::Provider
        }
    }

    /// 更新分组方式偏好。
    ///
    /// 参数:
    /// - `group_by`: 目标分组维度
    pub(crate) fn set_group_by(&mut self, group_by: ModelGroupBy) {
        self.group_by_maker = group_by == ModelGroupBy::Maker;
    }

    /// 读取指定后端的模型列表偏好快照（未配置时返回空默认值）。
    ///
    /// 参数:
    /// - `backend_id`: 规范后端标识（如 `"builtin"`）
    ///
    /// 返回:
    /// - 对应后端的 [`BackendModelPrefs`]
    pub(crate) fn backend_prefs(&self, backend_id: &str) -> BackendModelPrefs {
        self.backends
            .get(backend_id)
            .cloned()
            .unwrap_or_default()
    }

    /// 更新指定后端的模型列表偏好。
    ///
    /// 参数:
    /// - `backend_id`: 规范后端标识
    /// - `prefs`: 更新后的后端偏好
    pub(crate) fn set_backend_prefs(&mut self, backend_id: &str, prefs: BackendModelPrefs) {
        if !prefs.only_picked
            && prefs.hidden.is_empty()
            && prefs.picked.is_empty()
            && prefs.custom_order.is_empty()
        {
            self.backends.remove(backend_id);
        } else {
            self.backends.insert(backend_id.to_owned(), prefs);
        }
    }

    /// 从默认配置路径加载模型列表偏好（测试模式下直接返回默认值）。
    ///
    /// 返回:
    /// - 加载得到的 [`ModelPickerPrefs`]
    pub(crate) fn load() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        let Some(path) = default_prefs_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    /// 从显式路径加载模型列表偏好（供生产与单元测试共用）。
    ///
    /// 参数:
    /// - `path`: JSON 文件路径
    ///
    /// 返回:
    /// - 解析成功返回对应配置，文件不存在或格式损坏时返回默认值
    #[allow(
        clippy::disallowed_methods,
        reason = "模型选择器偏好文件仅保存在本机配置目录"
    )]
    pub(crate) fn load_from_path(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return Self::default();
        };
        let group_by_maker = val
            .get("group_by_maker")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut backends = HashMap::new();
        if let Some(map) = val.get("backends").and_then(Value::as_object) {
            for (k, v) in map {
                backends.insert(k.clone(), BackendModelPrefs::from_json(v));
            }
        }
        Self {
            group_by_maker,
            backends,
        }
    }

    /// 持久化保存至默认配置路径（测试模式下跳过写盘）。
    pub(crate) fn save(&self) {
        if cfg!(test) {
            return;
        }
        let Some(path) = default_prefs_path() else {
            return;
        };
        self.save_to_path(&path);
    }

    /// 持久化保存至显式路径（自动创建父目录）。
    ///
    /// 参数:
    /// - `path`: 目标 JSON 路径
    #[allow(
        clippy::disallowed_methods,
        reason = "模型选择器偏好文件仅保存在本机配置目录"
    )]
    pub(crate) fn save_to_path(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut root = Map::new();
        root.insert("group_by_maker".into(), Value::Bool(self.group_by_maker));
        if !self.backends.is_empty() {
            let mut bmap = Map::new();
            let mut keys: Vec<&String> = self.backends.keys().collect();
            keys.sort();
            for k in keys {
                bmap.insert(k.clone(), self.backends[k].to_json());
            }
            root.insert("backends".into(), Value::Object(bmap));
        }
        if let Ok(json) = serde_json::to_string_pretty(&Value::Object(root)) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn strings_to_json(list: &[String]) -> Value {
    Value::Array(list.iter().cloned().map(Value::String).collect())
}

fn json_to_strings(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// 定位与 `prefs.json` 同级的 `model_picker.json` 路径。
fn default_prefs_path() -> Option<PathBuf> {
    winc_agent::paths::prefs_path().map(|p| p.with_file_name("model_picker.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, active: bool) -> ModelEntry {
        ModelEntry {
            id: id.into(),
            provider: Some("p".into()),
            model_name: id.into(),
            label: id.into(),
            detail: String::new(),
            active,
            maker_key: String::new(),
            maker_label: "其他".into(),
            context_short: String::new(),
        }
    }

    #[test]
    fn only_picked_switch_preserves_visible_set_and_hides_future_models() {
        let items = vec![mk("p/a", true), mk("p/b", false), mk("p/c", false)];
        let mut hidden = HashSet::from(["p/c".to_owned()]);
        let mut prefs = BackendModelPrefs::default();
        prefs.sync_visibility(&items, &hidden);

        // 1. 黑名单模式下新模型 p/d 默认显示
        assert!(!prefs.is_hidden("p/b", false));
        assert!(prefs.is_hidden("p/c", false));
        assert!(!prefs.is_hidden("p/d", false));

        // 2. 开启「只显示我勾选的模型」后，既有可见集合不变，但新模型 p/d 默认隐藏
        prefs.set_only_picked(true, &items, &hidden);
        assert!(!prefs.is_hidden("p/a", true));
        assert!(!prefs.is_hidden("p/b", false));
        assert!(prefs.is_hidden("p/c", false));
        assert!(prefs.is_hidden("p/d", false));

        // 3. 活跃模型无论名单如何均不可隐藏
        hidden.insert("p/a".into());
        assert!(!prefs.is_hidden("p/a", true));
    }

    #[test]
    fn round_trip_json_persistence() {
        let dir = std::env::temp_dir().join(format!("winc-mp-prefs-{}", std::process::id()));
        let path = dir.join("model_picker.json");
        let mut prefs = ModelPickerPrefs::default();
        prefs.set_group_by(ModelGroupBy::Maker);
        prefs.set_backend_prefs(
            "builtin",
            BackendModelPrefs {
                hidden: vec!["p/m1".into()],
                picked: vec![],
                only_picked: false,
                custom_order: vec!["p/m2".into(), "p/m3".into()],
            },
        );
        prefs.save_to_path(&path);
        let loaded = ModelPickerPrefs::load_from_path(&path);
        assert_eq!(loaded, prefs);
        let _ = std::fs::remove_dir_all(dir);
    }
}
