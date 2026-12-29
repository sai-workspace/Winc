//! 用户与项目配置的读取、校验、序列化和写回。

use super::*;
use crate::files::{write_atomic, write_private};
use crate::json;

impl Config {
    /// 编辑区字号的合法范围（点）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限取自调参。
    pub const EDITOR_SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=32.0;
    /// 编辑区行高与字号之比的合法范围。
    ///
    /// 下限 1.2：汉字字形接近占满字身，1 倍时上下两行的汉字相接（macOS 上 12 号字实测），1.2 倍时
    /// 留出约 0.2 个字号的间隙。上限 2 即双倍行距，取自调参：一屏的行数已降到默认的约 77%。
    /// 超出范围的值在读入时忽略并报告。
    pub const LINE_HEIGHT_RANGE: std::ops::RangeInclusive<f32> = 1.2..=2.0;
    /// 鼠标滚轮每格滚动距离倍数的合法范围。
    pub const WHEEL_SPEED_RANGE: std::ops::RangeInclusive<f32> = 0.25..=5.0;
    /// 界面字号的合法范围（点）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限取自调参。
    pub const UI_SIZE_RANGE: std::ops::RangeInclusive<f32> = 8.0..=24.0;
    /// 界面缩放的合法范围（百分比）。
    ///
    /// 下限时 13 点的界面文字约为 9 点，仍可辨认；上限时 4K 屏幕在系统缩放为 100% 的情况下，
    /// 界面与 1080p 屏幕上的原始大小相同。超出范围的值在读入时忽略并报告，小数取整。
    pub const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 70.0..=200.0;
    /// 字重的合法范围；超出的值在读入时忽略并报告，小数取整。
    pub const FONT_WEIGHT_RANGE: std::ops::RangeInclusive<f32> = 100.0..=900.0;
    /// 默认的字重。
    pub const FONT_WEIGHT: u16 = 400;
    /// 长行参考线所在列的可用范围（列）；超出的项在读入时忽略并报告。
    ///
    /// 下限 1；上限取自调参，比常见的行宽约定（80、100、120 列）大一个数量级，用于排除写错的值。
    pub const RULER_RANGE: std::ops::RangeInclusive<usize> = 1..=1000;
    /// 背景图片不透明度的合法范围（百分比）：0 时不显示图片，100 时图片完全遮住底色。
    ///
    /// 超出范围的值在读入时忽略并报告。
    pub const BACKGROUND_OPACITY_RANGE: std::ops::RangeInclusive<f32> = 0.0..=100.0;
    /// 背景图片不透明度的默认值（百分比）。
    pub const BACKGROUND_OPACITY: f32 = 15.0;
    /// 制表符长度的合法范围（空格数）。
    ///
    /// 超出范围的值在读入时忽略并报告；上下限取自调参。
    pub const TAB_WIDTH_RANGE: std::ops::RangeInclusive<f32> = 1.0..=16.0;
    /// 标签数量上限的合法范围（个）；0 为不限制。
    ///
    /// 超出范围的值在读入时忽略并报告；上限取自调参，足够多又不会让标签栏无法使用。
    pub const MAX_TABS_RANGE: std::ops::RangeInclusive<f32> = 0.0..=99.0;
    /// Vim 模式下光标与窗口上下边缘之间保留行数的可用范围（行）。
    ///
    /// 超出范围的值在读入时忽略并报告；上限取自调参，超过窗口高度一半的值效果相同。
    pub const VIM_SCROLL_OFF_RANGE: std::ops::RangeInclusive<f32> = 0.0..=999.0;
    /// Vim 模式下复制之后高亮时间的可用范围（毫秒）。
    ///
    /// 超出范围的值在读入时忽略并报告；上限取自调参，更长的高亮妨碍阅读。
    pub const VIM_YANK_HIGHLIGHT_RANGE: std::ops::RangeInclusive<f32> = 0.0..=5_000.0;
    /// Vim 模式下映射等待后续按键的时间的可用范围（毫秒）。
    ///
    /// 超出范围的值在读入时忽略并报告；上限取自调参，更长的等待与不超时无异。
    pub const VIM_TIMEOUT_LEN_RANGE: std::ops::RangeInclusive<f32> = 0.0..=60_000.0;
    /// 等待模型响应的默认最长时间（秒）。
    ///
    /// 取自调参：提交信息的回答很短，响应时间通常远短于 30 秒；推理较慢的模型可在设置中调大。
    pub const AI_TIMEOUT: u64 = 30;
    /// 等待模型响应的最长时间的合法范围（秒）。
    ///
    /// 超出范围的值在读入时忽略并报告；上限取自调参，更长的等待与服务失去响应无异。
    pub const AI_TIMEOUT_RANGE: std::ops::RangeInclusive<f32> = 10.0..=600.0;
    /// 行尾 Git Blame 悬浮卡片显示延迟的默认值（毫秒）。
    pub const GIT_INLINE_BLAME_HOVER_DELAY: u64 = 900;
    /// 行尾 Git Blame 悬浮卡片显示延迟的合法范围（毫秒）。
    pub const GIT_INLINE_BLAME_HOVER_DELAY_RANGE: std::ops::RangeInclusive<f32> = 0.0..=5000.0;
    /// 语言服务器初始化握手的默认最长等待时间（秒）。
    pub const LSP_INITIALIZE_TIMEOUT: u64 = 15;
    /// 语言服务器初始化超时秒数的合法范围（5 到 600 秒）。
    pub const LSP_INITIALIZE_TIMEOUT_RANGE: std::ops::RangeInclusive<f32> = 5.0..=600.0;
    /// 查找仓库的默认层数：覆盖「目录 / 分组 / 项目」这样的常见结构；扫描在后台进行，有目录项总数
    /// 的上限，较深的层数不会拖慢界面。
    pub const REPOSITORY_SCAN_DEPTH: usize = 3;
    /// 查找仓库层数的合法范围。
    ///
    /// 超出范围的值在读入时忽略并报告。
    pub const REPOSITORY_SCAN_DEPTH_RANGE: std::ops::RangeInclusive<f32> = 1.0..=8.0;
    /// 终端回滚缓冲行数的合法范围。
    ///
    /// 超出范围的值在读入时忽略并报告；上限 1000000 行取自调参，限制回滚缓冲占用的内存。
    pub const SCROLLBACK_RANGE: std::ops::RangeInclusive<f32> = 0.0..=1_000_000.0;
    /// 终端最低对比度的合法范围（WCAG 对比度，1 和 0 都表示不保护）。
    ///
    /// 上限 21 是 WCAG 对比度的最大值，即黑底白字之比。
    pub const CONTRAST_RANGE: std::ops::RangeInclusive<f32> = 0.0..=21.0;

    /// 读取用户级配置，返回配置和读取过程中发现的问题（可能有多条）。
    ///
    /// 配置文件不存在或无法确定配置路径时返回默认值；内容无法理解的部分同样退回默认值，
    /// 原因写入问题列表，由调用方提示用户。
    pub fn load() -> (Config, Vec<ConfigProblem>) {
        config_path().map_or_else(Default::default, |path| Self::load_from(&path))
    }

    /// 读取指定文件中的配置，文件不存在时返回默认值。
    pub fn load_from(path: &Path) -> (Config, Vec<ConfigProblem>) {
        let (config, problems, _) = Self::load_with_source(path);
        (config, problems)
    }

    /// 启动时保留原文供快捷键检查定位，避免重复读取。
    pub fn load_with_source(path: &Path) -> (Config, Vec<ConfigProblem>, String) {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let (config, problems) = Self::parse_at(path, &text, false);
                (config.unwrap_or_default(), problems, text)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
            Err(e) => (
                Config::default(),
                vec![ConfigProblem::file(
                    path,
                    t!("config-read-failed", error = e.to_string()),
                )],
                String::new(),
            ),
        }
    }

    /// 重新读取用户配置，读取失败或顶层不是对象时保留现有设置。
    pub fn reload_from(path: &Path) -> Option<(Config, Vec<ConfigProblem>)> {
        let text = std::fs::read_to_string(path).ok()?;
        let (config, problems) = Self::parse_at(path, &text, false);
        Some((config?, problems))
    }

    /// 解析未指定来源的用户配置。
    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let (config, problems) = Self::parse_at(Path::new("config.json"), text, false);
        (
            config.unwrap_or_default(),
            problems.iter().map(ToString::to_string).collect(),
        )
    }

    /// 按用户或项目配置解析文件，无效时返回空值以保留当前设置。
    pub fn parse_at(
        path: &Path,
        text: &str,
        project: bool,
    ) -> (Option<Config>, Vec<ConfigProblem>) {
        let root = match problem::root(path, text) {
            Ok(root) => root,
            Err(problems) => return (None, problems),
        };
        let mut config = Config::default();
        let mut pending = problem::Pending::default();
        let mut problems = pending.root();
        let sections = if project { PROJECT_SECTIONS } else { SECTIONS };
        let top = if project { &[][..] } else { TOP_LEVEL };
        for &(name, fields) in sections {
            if let Some(section) = root.get(name) {
                read_section(&mut config, name, fields, section, &mut problems.key(name));
            }
        }
        for field in top {
            if let Some(value) = root.get(field.key) {
                (field.read)(&mut config, value, field.key, &mut problems.key(field.key));
            }
        }
        if let Json::Object(object) = &root {
            for key in object.keys() {
                if sections.iter().any(|(name, _)| name == key) || find(top, key).is_some() {
                    continue;
                }
                let allowed = sections
                    .iter()
                    .map(|s| s.0)
                    .chain(top.iter().map(|f| f.key));
                let message = if project && user_only(key) {
                    t!("config-project-user-only", key = key.as_str())
                } else if project {
                    t!("config-project-unsupported-key", key = key.as_str())
                } else {
                    t!("config-unknown-key", key = key.as_str())
                };
                problems.key(key).unknown(key, allowed, message);
            }
        }
        (Some(config), pending.finish(path, text))
    }

    /// 远端连接目标 `target` 是否命中 `remote.ignoreRecentHosts`，命中时不写入最近目录与最近
    /// 文件列表。
    pub fn ignores_recent_host(&self, target: &winc_backend::Target) -> bool {
        fields::hosts::matches_ignored_host(&self.remote_ignore_recent_hosts, target)
    }

    /// 序列化为缩进 2 个空格的 JSON，只写出有值的项。
    ///
    /// 各节和各项按固定顺序写出，按严格 JSON 编码，不写注释。
    pub fn to_json(&self) -> String {
        self.render(None, None)
    }

    /// 名为 `name` 的设置（节名加键名如 `editor.size`，或顶层的键如 `theme`）是否写了值；
    /// 没有这项设置时为否。
    pub fn is_set(&self, name: &str) -> bool {
        fields::named(name).is_some_and(|field| (field.write)(self).is_some())
    }

    /// 去掉名为 `name` 的设置的值，使它回到默认；其余各项不变。
    pub fn unset(&mut self, name: &str) {
        let Some(Json::Object(mut root)) = Json::parse(&self.to_json()) else {
            return;
        };
        match name.split_once('.') {
            Some((section, key)) => {
                if let Some(Json::Object(values)) = root.get_mut(section) {
                    values.remove(key);
                }
            }
            None => {
                root.remove(name);
            }
        }
        *self = Config::parse(&Json::Object(root).compact()).0;
    }

    /// 序列化为缩进 2 个空格的 JSON：各节和各项按 [`SECTIONS`]、[`TOP_LEVEL`] 的顺序写出，只写出
    /// 有值的项。
    ///
    /// `original` 是磁盘上原有配置的顶层对象和上次读入或写出该文件时的 `base`。给出时：
    ///
    /// - 相对 `base` 修改过的项写 `self` 中的值，`self` 中没有值的项不写出。
    /// - 没有修改的项和节按原文件写出，包括读入时报告并忽略的值（例如超出范围的值）。
    /// - 不认识的键原样保留：节内的键写在该节已知的项之后，顶层的键写在最后。
    fn render(
        &self,
        original: Option<(&BTreeMap<String, Json>, &Config)>,
        mut servers: Option<BTreeMap<String, Json>>,
    ) -> String {
        /// 顶层的一项：按固定顺序写出的一节，或单个值。
        enum Entry<'a> {
            Section(&'a str, Vec<(&'a str, Json)>),
            Value(Json),
        }

        let changed = |field: &Field| {
            original.is_none_or(|(_, base)| (field.write)(self) != (field.write)(base))
        };
        // 一项要写出的值：修改过的项取 `self` 中的值，没有修改的项取原文件同一对象（`old`）中的值。
        let value = |field: &Field, old: Option<&BTreeMap<String, Json>>| {
            if changed(field) {
                (field.write)(self)
            } else {
                old?.get(field.key).cloned()
            }
        };
        let root = original.map(|(root, _)| root);
        let mut entries = Vec::new();
        for &(name, fields) in SECTIONS {
            let old = root.and_then(|root| root.get(name));
            if let Some(old) = old.filter(|old| old.as_object().is_none())
                && !fields.iter().any(changed)
            {
                // 原文件中这一节不是对象（读入时已报告并忽略），节内的项也没有修改：原样保留。
                entries.push((name, Entry::Value(old.clone())));
                continue;
            }
            let old = old.and_then(Json::as_object);
            // 没有修改、新位置上也没有的项按从旧位置读入的值写出。
            let moved = |field: &Field| {
                let old = moved_from(root?, name, field.key)?;
                if changed(field) {
                    return None;
                }
                let mut disk = Config::default();
                (field.read)(
                    &mut disk,
                    old,
                    field.key,
                    &mut problem::Pending::default().root(),
                );
                Some((field.write)(&disk).unwrap_or_else(|| old.clone()))
            };
            let mut items: Vec<(&str, Json)> = fields
                .iter()
                .filter_map(|field| {
                    let current = if name == "lsp"
                        && field.key == "servers"
                        && let Some(servers) = servers.take()
                    {
                        (!servers.is_empty()).then_some(Json::Object(servers))
                    } else if name == "plugins" && changed(field) {
                        original.map_or_else(
                            || (field.write)(self),
                            |(_, base)| {
                                plugins::merge(
                                    field,
                                    self,
                                    base,
                                    old.and_then(|old| old.get(field.key)),
                                )
                            },
                        )
                    } else {
                        value(field, old)
                    };
                    Some((field.key, current.or_else(|| moved(field))?))
                })
                .collect();
            if let Some(old) = old {
                let unknown = old
                    .iter()
                    .filter(|(key, _)| find(fields, key).is_none() && !is_moved(name, key));
                items.extend(unknown.map(|(key, value)| (key.as_str(), value.clone())));
            }
            if !items.is_empty() {
                entries.push((name, Entry::Section(name, items)));
            }
        }
        for field in TOP_LEVEL {
            if let Some(value) = value(field, root) {
                entries.push((field.key, Entry::Value(value)));
            }
        }
        if let Some(original) = root {
            let unknown = original.iter().filter(|(key, _)| !is_known(key));
            entries.extend(unknown.map(|(key, value)| (key.as_str(), Entry::Value(value.clone()))));
        }

        let mut out = String::new();
        json::write_object(&mut out, 0, entries, |out, entry, indent| match entry {
            Entry::Section(section, items) => {
                let pairs = items.iter().map(|(key, value)| (*key, (*key, value)));
                json::write_object(out, indent, pairs, |out, (key, v), indent| {
                    edit::write_field(out, section, key, v, indent)
                });
            }
            Entry::Value(value) => value.write_into(out, indent),
        });
        out.push('\n');
        out
    }

    /// 读取 `root` 下的 `.winc/config.json`，采用格式化、文件及语言服务器的项目设置。
    /// 插件设置由 [`Config::load_project_plugins`] 读取。
    ///
    /// 文件不存在时返回 `None`；文件存在但无法读取或解析时仅返回问题，不提供配置。
    /// `root` 在远端主机上时经连接读取，须在后台线程调用。
    pub fn load_project(root: &Path) -> Option<(Option<Config>, Vec<ConfigProblem>)> {
        let path = project_config_path(root);
        match winc_backend::fs::read_to_string(&path) {
            Ok(text) => {
                let (mut config, problems) = Self::parse_at(&path, &text, true);
                if let Some(config) = &mut config {
                    config.plugins_active.clear();
                }
                Some((config, problems))
            }
            Err(e) if winc_backend::fs::is_absent(&e) => None,
            Err(e) => {
                let message = t!("config-project-read-failed", error = e.to_string());
                Some((None, vec![ConfigProblem::file(&path, message)]))
            }
        }
    }

    /// 读取项目配置中的插件开关。远端项目经文件后端读取。
    pub fn load_project_plugins(root: &Path) -> (BTreeMap<String, bool>, Vec<ConfigProblem>) {
        let path = project_config_path(root);
        let text = match winc_backend::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if winc_backend::fs::is_absent(&error) => return Default::default(),
            Err(error) => {
                let message = t!("config-project-read-failed", error = error.to_string());
                return (BTreeMap::new(), vec![ConfigProblem::file(&path, message)]);
            }
        };
        let (config, problems) = Self::parse_at(&path, &text, true);
        (config.unwrap_or_default().plugins_active, problems)
    }

    /// 是否写有凭据或可能含凭据的进程环境与服务器选项。
    fn has_credentials(&self) -> bool {
        let command_env = |commands: &BTreeMap<String, Vec<crate::LspCommand>>| {
            commands
                .values()
                .flatten()
                .any(|command| !command.env.is_empty())
        };
        self.ai_api_key.is_some()
            || !self.ai_headers.is_empty()
            || self.network_proxy.is_some()
            || !self.remote_env.is_empty()
            || command_env(&self.lsp_commands)
            || self.lsp_servers.values().any(|server| {
                !server.env.is_empty()
                    || server.settings.is_some()
                    || server.initialization_options.is_some()
            })
            || self
                .remote_hosts
                .values()
                .any(|host| !host.env.is_empty() || command_env(&host.lsp_commands))
    }

    /// 把相对 `base`（上次读入或写出该文件时的配置）修改过的项写入指定文件，目录不存在时先创建。
    ///
    /// 单独修改服务器命令时优先编辑对应的条目，保留注释。需要整份写出且原文件无法解析
    /// 或含有注释时，先原样另存为同目录下的 `config.json.bak`。
    /// Unix 上的备份使用私有权限；最终配置可能含凭据时也采用私有权限。
    ///
    /// # Errors
    ///
    /// 原文件无法读取、命令编辑与磁盘上的修改冲突、备份失败、目录创建失败或写入失败时返回错误。
    /// 命令编辑的冲突可由 [`CommandConflict::of`] 取出。
    pub fn save_to(&self, path: &Path, base: &Config) -> std::io::Result<Saved> {
        let old = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let root = if old.trim_ascii().is_empty() {
            Some((Json::Object(BTreeMap::new()), false))
        } else {
            std::str::from_utf8(&old).ok().and_then(Json::parse_jsonc)
        };
        let original = root.as_ref().and_then(|(root, _)| root.as_object());
        let comments = root.as_ref().is_some_and(|&(_, comments)| comments);

        let (edited, servers) =
            if let Some((root, source)) = original.zip(std::str::from_utf8(&old).ok()) {
                let source = if source.trim().is_empty() {
                    "{}\n"
                } else {
                    source
                };
                let edited = edit::prepare_command_save(self, base, root, source)
                    .map_err(|e| edit::CommandConflict::wrap(&e, source))?;
                let servers = if edited.is_none() {
                    edit::merge_lsp_server_settings(self, base, root)?
                } else {
                    None
                };
                (edited, servers)
            } else {
                (None, None)
            };
        let mut backup = None;
        if edited.is_none() && (original.is_none() || comments) {
            let path = path.with_extension("json.bak");
            write_private(&path, old)?;
            backup = Some(Backup { path, comments });
        }
        let text =
            edited.unwrap_or_else(|| self.render(original.map(|root| (root, base)), servers));
        let config = Config::parse(&text).0;
        if config.has_credentials() {
            write_private(path, text)?;
        } else {
            write_atomic(path, &text)?;
        }
        Ok(Saved { config, backup })
    }
}
