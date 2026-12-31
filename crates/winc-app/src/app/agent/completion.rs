//! 三触发符（`/` 命令、`#` 技能、`@` 工作区文件）补全弹出菜单查询、导航与采纳。

use super::App;

/// Winc 桌面 Agent 支持的全部内置本地斜杠指令描述（供 `/` 补全菜单展示）。
const LOCAL_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("new", "开启全新对话线程（保留旧线程后台并行）"),
    ("clear", "清空当前会话记录与上下文"),
    ("connect", "接入 OpenAI / Anthropic / Gemini 或自定义模型供应商"),
    ("model", "切换当前对话使用的模型"),
    ("predict", "选择输入预测模型或关闭预测 · Tab 接受灰字建议"),
    ("width", "设置对话显示宽度（较窄 / 稍宽 / 铺满）"),
    ("effort", "调节模型思考深度（off / low / medium / high / max）"),
    ("perm", "切换执行权限模式（default / accept-edits / plan / yolo，兼容 /mode）"),
    ("tree", "查看树状对话历史并交互式跳转或分支分叉"),
    ("fork", "从当前位置分叉创建独立子会话"),
    ("compact", "智能压缩早期对话上下文并生成检查点"),
    ("bg-tools", "将当前会话正在执行的搜索和命令转到后台（/bg）"),
    ("btw", "发起不写入主上下文、不打断运行中回合的旁路追问 (/btw [问题])"),
    (
        "goal",
        "管理目标、Token 预算和连续轮次（--budget 500k --max-turns 12）",
    ),
    (
        "persistent",
        "当前会话的新任务自动建立目标（on / off / status）",
    ),
    ("context", "查看上下文窗口占用、提示词缓存与分布详情"),
    ("stats", "查看本机用量统计、模型明细与估算费用"),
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

/// 判断输入文本是否命中 Winc 桌面端内置本地斜杠指令（供历史消息编辑框提交时分流本地指令）。
///
/// 参数:
/// - `trimmed`: 去除首尾空白后的输入正文
///
/// 返回:
/// - 命中本地斜杠指令或其别名时返回 `true`
pub(super) fn is_local_slash_input(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('/') else {
        return false;
    };
    let name = rest
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    LOCAL_SLASH_COMMANDS.iter().any(|(cmd, _)| *cmd == name)
        || matches!(
            name.as_str(),
            "mode" | "thinking" | "prompt" | "code-mode" | "memories" | "session" | "rename" | "bg"
        )
}

impl App {
    /// 读取当前激活补全输入源（历史消息就地编辑卡片打开时指向编辑框，否则指向底部主输入台）。
    fn active_completion_text_and_caret(&self) -> (&str, usize) {
        if let Some(edit) = &self.agent.history_edit {
            (edit.field.text(), edit.field.caret())
        } else {
            (self.agent.composer.text(), self.agent.composer.caret())
        }
    }

    /// 根据当前激活输入台（历史消息编辑框或底部主输入台）文字与光标偏移重算补全菜单。
    pub(crate) fn refresh_agent_completion(&mut self) {
        if self.agent.child_view.is_some() {
            self.agent.completion_menu = None;
            return;
        }
        let (text, caret) = self.active_completion_text_and_caret();
        let text = text.to_owned();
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
            &text,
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
                    &text,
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
            let (text, raw_caret) = self.active_completion_text_and_caret();
            let caret = raw_caret.min(text.len());
            let before = text[..caret].to_owned();
            let cwd = self.agent_cwd();
            if super::external_completion::detect_external_at_trigger(&before, &cwd).is_some() {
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

    /// 采纳当前选中的补全项写回当前激活输入框（历史编辑框或底部主输入台，`Tab` / 点击候选行）。
    pub(crate) fn accept_agent_completion(&mut self) {
        let Some(menu) = &self.agent.completion_menu else {
            return;
        };
        let Some(item) = menu.items.get(self.agent.completion_selected).cloned() else {
            return;
        };
        let replace_start = menu.replace_start;
        let is_dir = super::external_completion::is_directory_completion_item(&item);

        // 1. 写回当前激活输入源（历史编辑框优先，否则写回底部主输入台）
        if let Some(edit) = &mut self.agent.history_edit {
            let text = edit.field.text();
            let caret = edit.field.caret().min(text.len());
            let rs = replace_start.min(caret);
            let new_text = format!("{}{}{}", &text[..rs], item.insert_text, &text[caret..]);
            let new_caret = rs + item.insert_text.len();
            edit.field.set_text(&new_text);
            edit.field.set_caret(new_caret, false);
            if !is_dir {
                let tok = item.insert_text.trim();
                if tok.len() >= 2
                    && (tok.starts_with('#') || tok.starts_with('@'))
                    && !edit.committed_atoms.iter().any(|s| s == tok)
                {
                    edit.committed_atoms.push(tok.to_owned());
                }
            }
        } else {
            let text = self.agent.composer.text();
            let caret = self.agent.composer.caret().min(text.len());
            let rs = replace_start.min(caret);
            let new_text = format!("{}{}{}", &text[..rs], item.insert_text, &text[caret..]);
            let new_caret = rs + item.insert_text.len();
            self.agent.composer.set_text(&new_text);
            self.agent.composer.set_caret(new_caret, false);
            if !is_dir {
                self.register_committed_composer_atom(&item.insert_text);
            }
        }

        // 2. 外部目录候选采纳后无缝钻入下一级目录，不关闭菜单也不提前固化为文件原子
        if is_dir {
            self.agent.completion_selected = 0;
            self.refresh_agent_completion();
            self.request_redraw();
            return;
        }
        if self.agent.history_edit.is_some() {
            self.sync_history_edit_atoms_and_images();
        }
        self.agent.completion_menu = None;
        self.agent.completion_selected = 0;
        self.request_redraw();
    }

    /// 点击补全浮窗空白区时将焦点保持在当前激活输入框（历史编辑框或主输入台）。
    pub(in crate::app) fn focus_agent_completion_body(&mut self) {
        self.focus = crate::app::Focus::Agent(if self.agent.history_edit.is_some() {
            super::AgentFocus::HistoryEdit
        } else {
            super::AgentFocus::Composer
        });
        self.request_redraw();
    }

    /// 鼠标点击补全候选项时激活对应索引并分发至当前激活输入框的采纳/执行流程。
    pub(in crate::app) fn activate_agent_completion_item(&mut self, idx: usize) {
        self.agent.completion_selected = idx;
        if self.agent.history_edit.is_some() {
            self.agent_history_edit_enter(false);
        } else {
            self.agent_composer_enter(false);
        }
    }

    /// 暂时关闭当前触发位置上的补全菜单（`Esc`）。
    pub(crate) fn dismiss_agent_completion(&mut self) -> bool {
        if self.agent.completion_menu.is_some() {
            let caret = self.active_completion_text_and_caret().1;
            self.agent.completion_suppress_offset = Some(caret);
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
