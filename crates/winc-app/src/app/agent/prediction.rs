//! 【输入预测】【桌面交互】把临时建议与已编辑的内容分开，复用内核的预测模型设置。

use winc_agent::kernel::prediction::PredictionMenu;

use super::App;
use super::modals::{AgentPickerItem, AgentPickerKind};

impl App {
    /// 【输入预测】【接收建议】按当前标签的 `prompt_id` 校验候选 `text`，忽略已开始编辑的草稿，无返回值。
    pub(super) fn receive_agent_prediction(&mut self, prompt_id: u64, text: String) {
        if self.agent.busy
            || self.agent.connecting
            || self.agent.async_turn_last_event.is_some()
            || !self.agent.prompt_queue.is_empty()
            || self.agent.active_bot.is_some()
        {
            return;
        }
        if self.agent.child_view.is_some() || self.agent_prediction_draft_empty() {
            self.agent.transcript.receive_prediction(prompt_id, text);
            self.request_redraw();
        }
    }

    /// 【输入预测】【草稿隔离】无参数，返回当前输入框是否没有正文、附件或正在组字的输入法文本。
    fn agent_prediction_draft_empty(&self) -> bool {
        self.agent.composer.text().is_empty()
            && self.agent.attached_contexts.is_empty()
            && self.agent.attached_images.is_empty()
            && self.agent.pasted_blocks.is_empty()
            && self.ime.field_preedit.is_empty()
    }

    /// 【输入预测】【可见建议】无参数，返回内置主会话空输入框可以显示和接受的建议全文。
    pub(crate) fn visible_agent_prediction(&self) -> Option<&str> {
        let text = self.agent.transcript.input_prediction()?;
        (self.active_agent_is_builtin()
            && self.agent.transcript.session_id.is_some()
            && !self.agent.busy
            && !self.agent.connecting
            && self.agent.async_turn_last_event.is_none()
            && self.agent.active_bot.is_none()
            && self.agent.child_view.is_none()
            && self.agent.completion_menu.is_none()
            && self.agent.modal.is_none()
            && self.agent.permission.is_none()
            && self.agent.elicitation.is_none()
            && self.agent.prompt_queue.is_empty()
            && self.agent_prediction_draft_empty())
        .then_some(text)
    }

    /// 【输入预测】【接受建议】无参数，仅普通 Tab 把可见候选插入草稿，返回是否消费按键。
    pub(in crate::app) fn accept_agent_prediction(&mut self) -> bool {
        if !self.pointer.modifiers.is_empty() {
            return false;
        }
        let Some(text) = self.visible_agent_prediction().map(str::to_owned) else {
            return false;
        };
        self.agent.composer.insert(&text);
        self.on_agent_composer_changed();
        self.reset_blink();
        true
    }

    /// 【输入预测】【收起建议】无参数，取消等待中的候选，仅在有预览时消费 Esc 并保留输入焦点。
    pub(in crate::app) fn dismiss_agent_prediction(&mut self) -> bool {
        if self.agent.child_view.is_some() || self.agent.completion_menu.is_some() {
            return false;
        }
        let visible = self.visible_agent_prediction().is_some();
        self.agent.transcript.dismiss_prediction();
        if visible {
            self.request_redraw();
        }
        visible
    }

    /// 【输入预测】【设置命令】按 /predict 参数 arg 打开选择器或更新共享配置，保留正文模型，无返回值。
    pub(super) fn handle_agent_prediction_command(&mut self, arg: &str) {
        if !self.active_agent_is_builtin() || self.agent.active_bot.is_some() {
            self.agent.push_toast("输入预测仅用于内置主会话", true);
            return;
        }
        if matches!(arg, "" | "model") {
            self.open_agent_picker(AgentPickerKind::Prediction);
            return;
        }
        let launch = self.agent_launch_config();
        let Some(path) = &launch.models_path else {
            self.agent.push_toast("无法定位 agent.json", true);
            return;
        };
        // 1. 【输入预测】【保存配置】仅在成功后清除各标签的预览并通知内置内核
        match PredictionMenu::save(path, &launch, arg) {
            Ok(config) => {
                self.agent.transcript.dismiss_prediction();
                for slot in self.agent.parallel_sessions.values_mut() {
                    slot.transcript.dismiss_prediction();
                }
                self.apply_agent_config_option("__reload_prediction__", "");
                let value = match config.selected() {
                    "off" => "已关闭",
                    "auto" => "跟随正文模型",
                    key => key,
                };
                self.agent.push_toast(format!("输入预测 · {value}"), false);
            }
            Err(error) => self
                .agent
                .push_toast(format!("无法保存预测设置 · {error:#}"), true),
        }
        self.request_redraw();
    }

    /// 【输入预测】【模型选项】无参数，返回当前可用模型与开关选项，配置读取失败时提示并返回空。
    pub(super) fn agent_prediction_items(&mut self) -> Option<Vec<AgentPickerItem>> {
        let launch = self.agent_launch_config();
        let Some(path) = &launch.models_path else {
            self.agent.push_toast("无法定位 agent.json", true);
            return None;
        };
        let menu = PredictionMenu::load(path, &launch)
            .map_err(|error| {
                self.agent
                    .push_toast(format!("无法读取预测设置 · {error:#}"), true);
            })
            .ok()?;
        let current = menu.config.selected();
        let mut items = vec![
            AgentPickerItem {
                id: "auto".into(),
                label: "跟随正文模型".into(),
                detail: "每次回复后额外请求一次 · Tab 接受".into(),
                badge: String::new(),
                active: current == "auto",
            },
            AgentPickerItem {
                id: "off".into(),
                label: "关闭输入预测".into(),
                detail: "停止发送预测请求".into(),
                badge: String::new(),
                active: current == "off",
            },
        ];
        for (id, label) in menu.models {
            items.push(AgentPickerItem {
                active: id.eq_ignore_ascii_case(current),
                detail: id.clone(),
                id,
                label,
                badge: String::new(),
            });
        }
        Some(items)
    }
}
