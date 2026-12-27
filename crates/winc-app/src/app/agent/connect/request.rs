//! 【模型请求】【桌面表单】供应商和单模型分别持有草稿，只有应用或保存时才更新上一级。

use winc_agent::kernel::ai::{RequestConfig, RequestField};
use winc_agent::kernel::config_store::ProviderRequests;

use super::{ConnectFormField, ProviderEditorState, field_with_text};
use crate::field::TextField;

pub(crate) struct RequestFields {
    pub(crate) inputs: [TextField; 4],
    pub(crate) expanded: bool,
    pub(crate) reveal: bool,
}

impl RequestFields {
    pub(crate) const ORDER: [RequestField; 4] = [
        RequestField::Headers,
        RequestField::Body,
        RequestField::Timeout,
        RequestField::Retries,
    ];

    /// 【模型请求】【回填】依据 config 返回只含本级原值的文本框，请求头默认遮罩。
    pub(crate) fn new(config: &RequestConfig) -> Self {
        let [headers, body, timeout, retries] = config.fields();
        Self {
            inputs: [
                field_with_text(&headers, true),
                field_with_text(&body, false),
                field_with_text(&timeout, false),
                field_with_text(&retries, false),
            ],
            expanded: false,
            reveal: false,
        }
    }

    /// 【模型请求】【字段导航】在 order 尾部追加展开后的字段，返回当前页面的输入顺序。
    pub(super) fn navigation(&self, mut order: Vec<ConnectFormField>) -> Vec<ConnectFormField> {
        if self.expanded {
            order.extend(Self::ORDER.map(ConnectFormField::Request));
        }
        order
    }

    /// 【模型请求】【鼠标命中】返回可见区域内坐标 (x, y) 对应的字段，折叠时返回空。
    pub(super) fn field_at(&self, x: f32, y: f32) -> Option<ConnectFormField> {
        if !self.expanded {
            return None;
        }
        self.inputs
            .iter()
            .position(|input| input.view.area.contains(x, y))
            .map(|index| ConnectFormField::Request(Self::ORDER[index]))
    }

    /// 【模型请求】【校验】解析当前四个输入值，返回配置或需要聚焦的字段及简短原因。
    pub(super) fn parse(&self) -> Result<RequestConfig, (ConnectFormField, String)> {
        RequestConfig::from_fields(self.inputs.each_ref().map(|input| input.text()))
            .map_err(|err| (ConnectFormField::Request(err.0), err.1.to_owned()))
    }

    /// 【模型请求】【显隐切换】按 `reveal_only` 切换头部明文或展开状态，同步 focused，收起时恢复遮罩，无返回值。
    fn toggle(
        &mut self,
        reveal_only: bool,
        focused: &mut ConnectFormField,
        parent: ConnectFormField,
    ) {
        if reveal_only {
            self.reveal = !self.reveal;
        } else {
            self.expanded = !self.expanded;
            self.reveal = false;
            if self.expanded {
                *focused = ConnectFormField::Request(RequestField::Headers);
            } else if matches!(focused, ConnectFormField::Request(_)) {
                *focused = parent;
            }
        }
        let headers = &mut self.inputs[RequestField::Headers as usize];
        *headers = field_with_text(headers.text(), !self.reveal);
    }
}

impl ProviderEditorState {
    /// 【模型请求】【路由切换】在当前页切换请求表单或仅切换请求头明文 `reveal_only`，无返回值。
    pub(super) fn toggle_request(&mut self, reveal_only: bool) {
        if let Some(settings) = &mut self.model_settings {
            settings.request.toggle(
                reveal_only,
                &mut settings.focused,
                ConnectFormField::ModelSettingsBaseUrl,
            );
            settings.reveal_focus = settings.request.expanded;
        } else {
            self.request
                .toggle(reveal_only, &mut self.focused, ConnectFormField::ApiKey);
            self.cursor.reveal = self.request.expanded;
        }
    }

    /// 【模型请求】【供应商校验】返回本级配置，错误时展开对应输入框并清除旧测试反馈。
    pub(super) fn provider_request(&mut self) -> Option<RequestConfig> {
        match self.request.parse() {
            Ok(request) => Some(request),
            Err((field, message)) => {
                self.request.expanded = true;
                self.focused = field;
                self.cursor.reveal = true;
                self.clear_test_feedback();
                self.error = Some(message);
                None
            }
        }
    }

    /// 【模型请求】【保存草稿】汇总供应商默认值和各模型独立配置，校验失败时返回空。
    pub(super) fn request_draft(&mut self) -> Option<ProviderRequests> {
        Some(ProviderRequests {
            provider: self.provider_request()?,
            models: self.model_requests.clone(),
        })
    }
}
