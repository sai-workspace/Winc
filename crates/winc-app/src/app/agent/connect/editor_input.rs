//! 【Winc Agent】【供应商编辑器输入状态】管理字段映射、Tab 导航与输入区域命中判断。

use super::{ConnectFormField, ProviderEditorState};
use crate::field::TextField;

impl ProviderEditorState {
    /// 【Winc Agent】【供应商编辑器输入】返回当前焦点的可变文本框引用。
    pub(crate) fn focused_field_mut(&mut self) -> &mut TextField {
        match self.focused {
            ConnectFormField::ProviderId => &mut self.provider_id,
            ConnectFormField::BaseUrl => &mut self.base_url,
            ConnectFormField::ApiKey => &mut self.api_key,
            ConnectFormField::ModelFilter => &mut self.model_filter,
            ConnectFormField::ManualModelId => &mut self.manual_model,
            ConnectFormField::ModelSettingsName => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .name
            }
            ConnectFormField::ModelSettingsBaseUrl => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .base_url
            }
            ConnectFormField::ModelSettingsContextWindow => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .context_window
            }
            ConnectFormField::ModelSettingsContextLimit => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .context_limit
            }
            ConnectFormField::ModelSettingsMaxTokens => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .max_tokens
            }
            ConnectFormField::ModelSettingsCostInput => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .cost_input
            }
            ConnectFormField::ModelSettingsCostOutput => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .cost_output
            }
            ConnectFormField::ModelSettingsCostCacheRead => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .cost_cache_read
            }
            ConnectFormField::ModelSettingsCostCacheWrite => {
                &mut self
                    .model_settings
                    .as_mut()
                    .expect("模型设置打开时字段有效")
                    .cost_cache_write
            }
        }
    }

    /// 【Winc Agent】【供应商编辑器输入】按正向或反向顺序切换焦点。
    pub(crate) fn step_focus(&mut self, backward: bool) {
        if self.model_settings.is_some() {
            let order = [
                ConnectFormField::ModelSettingsName,
                ConnectFormField::ModelSettingsBaseUrl,
                ConnectFormField::ModelSettingsContextWindow,
                ConnectFormField::ModelSettingsContextLimit,
                ConnectFormField::ModelSettingsMaxTokens,
                ConnectFormField::ModelSettingsCostInput,
                ConnectFormField::ModelSettingsCostOutput,
                ConnectFormField::ModelSettingsCostCacheRead,
                ConnectFormField::ModelSettingsCostCacheWrite,
            ];
            let pos = order
                .iter()
                .position(|field| *field == self.focused)
                .unwrap_or(0);
            let next = if backward {
                (pos + order.len() - 1) % order.len()
            } else {
                (pos + 1) % order.len()
            };
            self.focused = order[next];
            if let Some(settings) = self.model_settings.as_mut() {
                settings.focused = order[next];
                settings.reveal_focus = true;
            }
            self.cursor.reveal = true;
            return;
        }
        let mut order = vec![
            ConnectFormField::ProviderId,
            ConnectFormField::BaseUrl,
            ConnectFormField::ApiKey,
        ];
        if !self.models.is_empty() {
            order.push(ConnectFormField::ModelFilter);
        }
        order.push(ConnectFormField::ManualModelId);
        let pos = order.iter().position(|f| *f == self.focused).unwrap_or(0);
        let next = if backward {
            (pos + order.len() - 1) % order.len()
        } else {
            (pos + 1) % order.len()
        };
        self.focused = order[next];
        self.cursor.reveal = true;
    }

    /// 【Winc Agent】【供应商编辑器输入】判断坐标是否落在任一输入框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.model_settings.as_ref().is_some_and(|settings| {
            [
                &settings.name,
                &settings.base_url,
                &settings.context_window,
                &settings.context_limit,
                &settings.max_tokens,
                &settings.cost_input,
                &settings.cost_output,
                &settings.cost_cache_read,
                &settings.cost_cache_write,
            ]
            .iter()
            .any(|field| field.view.area.contains(x, y))
        }) || self.provider_id.view.area.contains(x, y)
            || self.base_url.view.area.contains(x, y)
            || self.api_key.view.area.contains(x, y)
            || self.model_filter.view.area.contains(x, y)
            || self.manual_model.view.area.contains(x, y)
    }
}
