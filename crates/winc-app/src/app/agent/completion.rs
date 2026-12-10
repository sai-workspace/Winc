//! 三触发符（`/` 命令、`#` 技能、`@` 工作区文件）补全弹出菜单查询、导航与采纳。

use super::App;

/// Winc 桌面 Agent 支持的全部内置本地斜杠指令描述（供 `/` 补全菜单展示）。
const LOCAL_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("new", "开启全新对话线程（保留旧线程后台并行）"),
    ("clear", "清空当前会话记录与上下文"),
    ("connect", "接入 OpenAI / Anthropic / Gemini 或自定义模型供应商"),
    ("model", "切换当前对话使用的模型"),
    ("effort", "调节模型思考深度（off / low / medium / high / max）"),
    ("mode", "切换执行权限模式（default / accept-edits / plan / yolo）"),
    ("tree", "查看树状对话历史并交互式跳转或分支分叉"),
    ("fork", "从当前位置分叉创建独立子会话"),
    ("compact", "智能压缩早期对话上下文并生成检查点"),
    ("btw", "发起不写入主上下文、不打断运行中回合的旁路追问 (/btw [问题])"),
    ("goal", "设置或管理长程自治目标（Budget / Auto-Continue）"),
    ("context", "查看上下文窗口占用、提示词缓存与分布详情"),
    ("system-prompt", "只读审查当前组装的系统提示词与工具暴露列表"),
    ("prompt-config", "配置内置提示词（外部 AGENTS.md / xxx.md 路径与开头内置系统提示词，别名 /prompt）"),
    ("tools", "查看与切换工具标签风格（zh / en）或工具暴露策略"),
    ("jev", "管理 Jev System One 智能路由与权限审计策略"),
    ("codemode", "打开 Code Mode 持久 JS 沙箱配置面板或切换模式 (/codemode [ui|status|off|on|only])"),
    ("skills", "浏览并筛选可用 Skills 知识库"),
    ("memory", "管理项目与全局跨会话记忆（查询、编辑、增删、压缩自动提炼）"),
    ("acp", "切换内置内核或外置 ACP 后端，或执行 /acp config 配置入口与启动命令"),
    ("acp-config", "打开共享 ACP 配置面板（配置入口命令、启动命令、自定义后端与默认启动后端）"),
    ("reload", "校验并无重启热重载磁盘配置（models / prefs）"),
    ("help", "显示桌面 Agent 快捷键与命令速查"),
];

impl App {
    /// 根据当前 `composer` 文字与光标偏移重算补全菜单。
    pub(crate) fn refresh_agent_completion(&mut self) {
        let text = self.agent.composer.text();
        let caret = self.agent.composer.caret();
        if let Some(suppress_at) = self.agent.completion_suppress_offset {
            if caret == suppress_at {
                self.agent.completion_menu = None;
                return;
            }
            self.agent.completion_suppress_offset = None;
        }
        let is_builtin = self.active_agent_is_builtin();
        let cwd = self.agent_cwd();
        self.agent
            .completion
            .set_include_agy_builtin_skills(!is_builtin);
        let before = &text[..caret.min(text.len())];

        // 1. 优先判定工作区外路径 `@` 查询（`C:\`、`D:/`、`/`、`~/`、`../` 及带空格引号 `@"..."`），
        //    非外部路径 O(1) 返回 None，对原有工作区文件补全零开销
        if let Some((ext_menu, ext_scan)) = self
            .agent
            .external_completion
            .build_menu_nonblocking(&cwd, before)
        {
            self.agent.completion_menu = ext_menu;
            clamp_completion_selected(&self.agent.completion_menu, &mut self.agent.completion_selected);
            if let Some(req) = ext_scan {
                if cfg!(test) && self.agent.host.is_none() {
                    self.agent.external_completion.scan_sync_and_store(&req);
                    if let Some((ready_menu, _)) = self
                        .agent
                        .external_completion
                        .build_menu_nonblocking(&cwd, before)
                    {
                        self.agent.completion_menu = ready_menu;
                        clamp_completion_selected(
                            &self.agent.completion_menu,
                            &mut self.agent.completion_selected,
                        );
                    }
                } else {
                    self.ensure_agent_host_only();
                    if let Some(host) = &self.agent.host {
                        let _ = host.scan_external_dir_async(
                            req.dir_key,
                            req.dir_path,
                            req.generation,
                        );
                    }
                }
            }
            return;
        }

        // 2. 常规三触发符（`/` 命令、`#` 技能、`@` 当前工作区文件）补全
        let (menu, needs_file_scan) = self.agent.completion.build_menu_nonblocking(
            &cwd,
            text,
            before,
            LOCAL_SLASH_COMMANDS,
            &self.agent.available_commands,
        );
        self.agent.completion_menu = menu;
        clamp_completion_selected(&self.agent.completion_menu, &mut self.agent.completion_selected);
        if needs_file_scan && !cwd.trim().is_empty() {
            if cfg!(test) && self.agent.host.is_none() {
                let _ = self.agent.completion.files_for(&cwd);
                let (ready_menu, _) = self.agent.completion.build_menu_nonblocking(
                    &cwd,
                    text,
                    before,
                    LOCAL_SLASH_COMMANDS,
                    &self.agent.available_commands,
                );
                self.agent.completion_menu = ready_menu;
            } else {
                let generation = self.agent.completion.mark_files_scanning(&cwd);
                self.ensure_agent_host_only();
                if let Some(host) = &self.agent.host {
                    let _ = host.scan_completion_files_async(cwd, generation);
                }
            }
        }
    }

    /// 接收后台渐进扫描回传的工作区文件索引快照，并无阻塞刷新当前打开的 `@` 补全菜单。
    pub(in crate::app) fn handle_agent_completion_files(
        &mut self,
        cwd: String,
        generation: u64,
        files: Vec<String>,
        complete: bool,
    ) {
        if self
            .agent
            .completion
            .apply_scanned_files(&cwd, generation, files, complete)
            && self.agent.completion_menu.is_some()
        {
            self.refresh_agent_completion();
            self.request_redraw();
        }
    }

    /// 接收后台单层浅扫描回传的工作区外目录条目，并无阻塞刷新当前 `@` 外部路径补全菜单。
    ///
    /// 参数:
    /// - `res`: 后台单层目录扫描结果快照
    pub(in crate::app) fn handle_agent_external_dir_entries(
        &mut self,
        res: winc_agent::ExternalDirScanResult,
    ) {
        if self.agent.external_completion.apply_scan_result(res) {
            let text = self.agent.composer.text();
            let caret = self.agent.composer.caret().min(text.len());
            let cwd = self.agent_cwd();
            if super::external_completion::detect_external_at_trigger(&text[..caret], &cwd).is_some()
            {
                self.refresh_agent_completion();
                self.request_redraw();
            }
        }
    }

    /// 上下移动补全菜单激活行。
    pub(crate) fn move_agent_completion(&mut self, delta: isize) {
        let Some(menu) = &self.agent.completion_menu else {
            return;
        };
        if menu.items.is_empty() {
            return;
        }
        let len = menu.items.len() as isize;
        let next = (self.agent.completion_selected as isize + delta).rem_euclid(len) as usize;
        self.agent.completion_selected = next;
        self.request_redraw();
    }

    /// 采纳当前选中的补全项写回输入框（`Tab` / 点击候选行）。
    pub(crate) fn accept_agent_completion(&mut self) {
        let Some(menu) = &self.agent.completion_menu else {
            return;
        };
        let Some(item) = menu.items.get(self.agent.completion_selected).cloned() else {
            return;
        };
        let text = self.agent.composer.text();
        let caret = self.agent.composer.caret().min(text.len());
        let replace_start = menu.replace_start.min(caret);
        let new_text = format!(
            "{}{}{}",
            &text[..replace_start],
            item.insert_text,
            &text[caret..]
        );
        let new_caret = replace_start + item.insert_text.len();
        self.agent.composer.set_text(&new_text);
        self.agent.composer.set_caret(new_caret, false);
        // 外部目录候选采纳后无缝钻入下一级目录，不关闭菜单也不提前固化为文件原子
        if super::external_completion::is_directory_completion_item(&item) {
            self.agent.completion_selected = 0;
            self.refresh_agent_completion();
            self.request_redraw();
            return;
        }
        // 登记已采纳的 `#skill` / `@file` 为原子令牌，支持后续单次 Backspace/Delete 整块删除
        self.register_committed_composer_atom(&item.insert_text);
        self.agent.completion_menu = None;
        self.agent.completion_selected = 0;
        self.request_redraw();
    }

    /// 暂时关闭当前触发位置上的补全菜单（`Esc`）。
    pub(crate) fn dismiss_agent_completion(&mut self) -> bool {
        if self.agent.completion_menu.is_some() {
            self.agent.completion_suppress_offset = Some(self.agent.composer.caret());
            self.agent.completion_menu = None;
            self.request_redraw();
            return true;
        }
        false
    }
}

fn clamp_completion_selected(
    menu: &Option<winc_agent::completion::CompletionMenu>,
    selected: &mut usize,
) {
    if let Some(m) = menu {
        if *selected >= m.items.len() {
            *selected = 0;
        }
    } else {
        *selected = 0;
    }
}
