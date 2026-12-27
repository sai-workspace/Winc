//! 【Winc Agent】【供应商编辑器输入】按当前路由分发输入、Tab 导航与鼠标命中。

use super::model_settings::ModelSettingsState;
use super::{ConnectFormField, ProviderEditorState};
use crate::field::TextField;

impl ModelSettingsState {
    /// 模型子页的输入顺序与网格从左到右、从上到下的阅读顺序一致。
    pub(crate) const FIELDS: [ConnectFormField; 9] = [
        ConnectFormField::ModelSettingsName,
        ConnectFormField::ModelSettingsBaseUrl,
        ConnectFormField::ModelSettingsContextWindow,
        ConnectFormField::ModelSettingsMaxTokens,
        ConnectFormField::ModelSettingsContextLimit,
        ConnectFormField::ModelSettingsCostInput,
        ConnectFormField::ModelSettingsCostOutput,
        ConnectFormField::ModelSettingsCostCacheRead,
        ConnectFormField::ModelSettingsCostCacheWrite,
    ];

    /// 【Winc Agent】【模型设置输入】按字段标识 field 返回绘制和编辑共用的文本框。
    pub(crate) fn field_mut(&mut self, field: ConnectFormField) -> &mut TextField {
        match field {
            ConnectFormField::Request(id) => &mut self.request.inputs[id as usize],
            ConnectFormField::ModelSettingsName => &mut self.name,
            ConnectFormField::ModelSettingsBaseUrl => &mut self.base_url,
            ConnectFormField::ModelSettingsContextWindow => &mut self.context_window,
            ConnectFormField::ModelSettingsMaxTokens => &mut self.max_tokens,
            ConnectFormField::ModelSettingsContextLimit => &mut self.context_limit,
            ConnectFormField::ModelSettingsCostInput => &mut self.cost_input,
            ConnectFormField::ModelSettingsCostOutput => &mut self.cost_output,
            ConnectFormField::ModelSettingsCostCacheRead => &mut self.cost_cache_read,
            ConnectFormField::ModelSettingsCostCacheWrite => &mut self.cost_cache_write,
            _ => unreachable!("供应商字段不能进入模型子页"),
        }
    }

    /// 【Winc Agent】【模型设置输入】返回窗口坐标 (x, y) 命中的可见字段，空白处返回 None。
    pub(crate) fn field_at(&self, x: f32, y: f32) -> Option<ConnectFormField> {
        [
            &self.name,
            &self.base_url,
            &self.context_window,
            &self.max_tokens,
            &self.context_limit,
            &self.cost_input,
            &self.cost_output,
            &self.cost_cache_read,
            &self.cost_cache_write,
        ]
        .into_iter()
        .position(|field| field.view.area.contains(x, y))
        .map(|index| Self::FIELDS[index])
        .or_else(|| self.request.field_at(x, y))
    }
}

impl ProviderEditorState {
    /// 【Winc Agent】【供应商编辑器输入】返回当前路由聚焦的文本框，父子页各自保留焦点。
    pub(crate) fn focused_field_mut(&mut self) -> &mut TextField {
        if let Some(settings) = &mut self.model_settings {
            return settings.field_mut(settings.focused);
        }
        match self.focused {
            ConnectFormField::Request(id) => &mut self.request.inputs[id as usize],
            ConnectFormField::ProviderId => &mut self.provider_id,
            ConnectFormField::BaseUrl => &mut self.base_url,
            ConnectFormField::ApiKey => &mut self.api_key,
            ConnectFormField::ModelFilter => &mut self.model_filter,
            ConnectFormField::ManualModelId => &mut self.manual_model,
            _ => unreachable!("模型字段不能进入供应商父页"),
        }
    }

    /// 【Winc Agent】【供应商编辑器输入】按 backward 指定的方向循环切换当前页焦点，无返回值。
    pub(crate) fn step_focus(&mut self, backward: bool) {
        if let Some(settings) = &mut self.model_settings {
            let order = settings
                .request
                .navigation(ModelSettingsState::FIELDS.to_vec());
            settings.focused = next_field(&order, settings.focused, backward);
            settings.reveal_focus = true;
            return;
        }
        let mut order = self.request.navigation(vec![
            ConnectFormField::ProviderId,
            ConnectFormField::BaseUrl,
            ConnectFormField::ApiKey,
        ]);
        if !self.models.is_empty() {
            order.push(ConnectFormField::ModelFilter);
        }
        order.push(ConnectFormField::ManualModelId);
        self.focused = next_field(&order, self.focused, backward);
        self.cursor.reveal = true;
    }

    /// 【Winc Agent】【供应商编辑器输入】返回窗口坐标 (x, y) 是否落在当前页的输入框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        if let Some(settings) = &self.model_settings {
            return settings.field_at(x, y).is_some();
        }
        self.provider_id.view.area.contains(x, y)
            || self.base_url.view.area.contains(x, y)
            || self.api_key.view.area.contains(x, y)
            || self.request.field_at(x, y).is_some()
            || self.model_filter.view.area.contains(x, y)
            || self.manual_model.view.area.contains(x, y)
    }
}

/// 【Winc Agent】【表单导航】从 order 中的当前字段 focused 出发，按 backward 指定的方向返回相邻字段。
fn next_field(
    order: &[ConnectFormField],
    focused: ConnectFormField,
    backward: bool,
) -> ConnectFormField {
    let pos = order
        .iter()
        .position(|field| *field == focused)
        .unwrap_or(0);
    let step = if backward { order.len() - 1 } else { 1 };
    order[(pos + step) % order.len()]
}
