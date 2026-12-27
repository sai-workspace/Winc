//! 【Winc Agent】【单模型高级配置动作】处理模型设置草稿、能力切换与校验应用。

use crate::app::agent::modals::AgentModal;
use crate::app::{App, Focus};

impl App {
    /// 【Winc Agent】【单模型高级配置】打开指定模型的独立设置草稿。
    pub(crate) fn connect_open_model_settings(&mut self, model_id: &str) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
            && !super::model_settings::open_model_settings(ed, model_id)
        {
            st.status_note = Some((format!("未找到模型 `{model_id}`"), true));
        }
        self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】校验并暂存设置，等待供应商保存时写盘。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn connect_save_model_settings(&mut self) {
        let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
            return;
        };
        let Some(ed) = &mut st.editor else {
            return;
        };
        let Some(mut settings) = ed.model_settings.take() else {
            return;
        };
        match settings.apply(ed) {
            Ok(()) => {
                ed.clear_test_feedback();
                ed.error = None;
                ed.focused = super::ConnectFormField::ModelFilter;
                st.status_note = Some(("单模型高级设置已暂存，保存供应商后生效".into(), false));
            }
            Err(error) => {
                if matches!(error.0, super::ConnectFormField::Request(_)) {
                    settings.request.expanded = true;
                }
                settings.focused = error.0;
                settings.reveal_focus = true;
                settings.error = Some(error);
                ed.model_settings = Some(settings);
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】切换当前模型的图片输入能力。
    pub(super) fn connect_toggle_model_images(&mut self) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(settings) = st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
        {
            settings.supports_images = !settings.supports_images;
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】切换当前模型的推理能力。
    pub(super) fn connect_toggle_model_reasoning(&mut self) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(settings) = st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
        {
            settings.reasoning = !settings.reasoning;
            if !settings.reasoning {
                settings.thinking_levels.clear();
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】设置当前模型的 Prompt Cache 保留策略。
    ///
    /// 参数:
    /// - retention: 模型级策略，空值表示继承供应商设置。
    ///
    /// 返回:
    /// - 无返回值。
    pub(super) fn connect_set_model_cache_retention(
        &mut self,
        retention: Option<winc_agent::kernel::ai::CacheRetention>,
    ) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(settings) = st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
        {
            settings.cache_retention = retention;
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】切换当前模型支持的思考等级。
    ///
    /// 参数:
    /// - level: 待切换的思考等级。
    pub(super) fn connect_toggle_model_thinking_level(
        &mut self,
        level: winc_agent::kernel::ai::ThinkingLevel,
    ) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(settings) = st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
            && settings.reasoning
        {
            if let Some(pos) = settings
                .thinking_levels
                .iter()
                .position(|item| *item == level)
            {
                settings.thinking_levels.remove(pos);
            } else {
                settings.thinking_levels.push(level);
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【单模型高级配置】设置模型协议覆盖，空值表示继承供应商协议。
    ///
    /// 参数:
    /// - api: 待设置的线协议。
    pub(super) fn connect_set_model_api(&mut self, api: Option<winc_agent::kernel::ai::WireApi>) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(settings) = st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
        {
            settings.api = api;
        }
        self.request_redraw();
    }
}
