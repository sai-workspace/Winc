//! `/connect` 供应商接入向导：快速预设 -> 参数表单 -> 异步模型发现 -> 勾选保存与内核热重载。

use winc_agent::ConnectDiscoveryEvent;
use winc_agent::acp::AcpCommand;
use winc_agent::kernel::ai::WireApi;
use winc_agent::kernel::config_store::{list_configured_providers, upsert_provider_models};
use winc_agent::kernel::discovery::match_score::derive_provider_id_from_url;
use winc_agent::kernel::discovery::{
    DiscoveredModel, ProtocolChoice, normalize_base_url,
};
use winc_agent::paths::kernel_models_path;

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

#[derive(Debug, Clone)]
pub(crate) struct ConnectPreset {
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) badge: String,
    pub(crate) provider_id: String,
    pub(crate) base_url: String,
    pub(crate) protocol: ProtocolChoice,
    pub(crate) api_key: String,
    pub(crate) is_existing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectFormField {
    ProviderId,
    BaseUrl,
    ApiKey,
    ManualModelId,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum ConnectStep {
    ChoosePreset {
        presets: Vec<ConnectPreset>,
        selected: usize,
    },
    EditForm {
        provider_id: TextField,
        base_url: TextField,
        api_key: TextField,
        protocol: ProtocolChoice,
        manual_model: TextField,
        focused: ConnectFormField,
        error: Option<String>,
    },
    Fetching {
        provider_label: String,
        base_url: String,
        provider_id: String,
        api_key: String,
        protocol: ProtocolChoice,
    },
    SelectModels {
        provider_id: String,
        base_url: String,
        api: WireApi,
        api_key: String,
        models: Vec<DiscoveredModel>,
        filter: TextField,
        selected_idx: usize,
        set_default: bool,
        enriched_count: usize,
    },
}

pub(crate) struct ConnectWizardState {
    pub(crate) step: ConnectStep,
    pub(crate) request_id: u64,
}

impl App {
    /// 打开三步 `/connect` 供应商接入向导并加载本地已有配置预设。
    pub(crate) fn open_agent_connect_wizard(&mut self) {
        self.ensure_agent_started();
        let mut presets = Vec::new();
        for existing in list_configured_providers(None) {
            presets.push(ConnectPreset {
                label: format!("已有供应商: {}", existing.id),
                detail: format!("{} · {} 个模型", existing.base_url, existing.model_count),
                badge: "已配置".into(),
                provider_id: existing.id,
                base_url: existing.base_url,
                protocol: existing
                    .api
                    .map(ProtocolChoice::from_wire_api)
                    .unwrap_or(ProtocolChoice::Auto),
                api_key: existing.api_key,
                is_existing: true,
            });
        }
        presets.extend([
            ConnectPreset {
                label: "OpenAI 官方".into(),
                detail: "https://api.openai.com/v1 · GPT / o 系列".into(),
                badge: "官方".into(),
                provider_id: "openai".into(),
                base_url: "https://api.openai.com/v1".into(),
                protocol: ProtocolChoice::OpenAiResponses,
                api_key: "$OPENAI_API_KEY".into(),
                is_existing: false,
            },
            ConnectPreset {
                label: "Anthropic Claude".into(),
                detail: "https://api.anthropic.com · Extended Thinking & Prompt Cache".into(),
                badge: "官方".into(),
                provider_id: "anthropic".into(),
                base_url: "https://api.anthropic.com".into(),
                protocol: ProtocolChoice::AnthropicMessages,
                api_key: "$ANTHROPIC_API_KEY".into(),
                is_existing: false,
            },
            ConnectPreset {
                label: "Google Gemini".into(),
                detail: "https://generativelanguage.googleapis.com/v1beta".into(),
                badge: "官方".into(),
                provider_id: "google".into(),
                base_url: "https://generativelanguage.googleapis.com/v1beta".into(),
                protocol: ProtocolChoice::GoogleGenerativeAi,
                api_key: "$GEMINI_API_KEY".into(),
                is_existing: false,
            },
            ConnectPreset {
                label: "DeepSeek".into(),
                detail: "https://api.deepseek.com/v1 · deepseek-chat / deepseek-reasoner".into(),
                badge: "官方".into(),
                provider_id: "deepseek".into(),
                base_url: "https://api.deepseek.com/v1".into(),
                protocol: ProtocolChoice::OpenAiCompletions,
                api_key: "$DEEPSEEK_API_KEY".into(),
                is_existing: false,
            },
            ConnectPreset {
                label: "OpenRouter / 自定义兼容网关".into(),
                detail: "自由填入 Base URL、API Key 并自动探测 `/models`".into(),
                badge: "自定义".into(),
                provider_id: "".into(),
                base_url: "https://openrouter.ai/api/v1".into(),
                protocol: ProtocolChoice::Auto,
                api_key: "".into(),
                is_existing: false,
            },
        ]);

        self.agent.modal = Some(AgentModal::Connect(ConnectWizardState {
            step: ConnectStep::ChoosePreset {
                presets,
                selected: 0,
            },
            request_id: 0,
        }));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 选定预设，进入第 2 步表单填写界面。
    pub(crate) fn connect_pick_preset(&mut self, index: usize) {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return;
        };
        let ConnectStep::ChoosePreset { presets, .. } = &wiz.step else {
            return;
        };
        let Some(p) = presets.get(index).cloned() else {
            return;
        };
        let mut provider_id = TextField::default();
        provider_id.set_text(&p.provider_id);
        let mut base_url = TextField::default();
        base_url.set_text(&p.base_url);
        let mut api_key = TextField::masked();
        api_key.set_text(&p.api_key);
        let manual_model = TextField::default();
        wiz.step = ConnectStep::EditForm {
            provider_id,
            base_url,
            api_key,
            protocol: p.protocol,
            manual_model,
            focused: ConnectFormField::ApiKey,
            error: None,
        };
        self.reset_blink();
        self.request_redraw();
    }

    /// 在第 2 步表单中轮转协议类型（Auto -> Responses -> Chat Completions -> Anthropic -> Gemini）。
    pub(crate) fn connect_cycle_protocol(&mut self) {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return;
        };
        let ConnectStep::EditForm { protocol, .. } = &mut wiz.step else {
            return;
        };
        *protocol = match *protocol {
            ProtocolChoice::Auto => ProtocolChoice::OpenAiResponses,
            ProtocolChoice::OpenAiResponses => ProtocolChoice::OpenAiCompletions,
            ProtocolChoice::OpenAiCompletions => ProtocolChoice::AnthropicMessages,
            ProtocolChoice::AnthropicMessages => ProtocolChoice::GoogleGenerativeAi,
            ProtocolChoice::GoogleGenerativeAi => ProtocolChoice::Auto,
        };
        self.request_redraw();
    }

    /// 在向导步骤间返回上一步。
    pub(crate) fn connect_go_back(&mut self) {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return;
        };
        match &wiz.step {
            ConnectStep::ChoosePreset { .. } => {
                self.agent.modal = None;
                self.focus = Focus::Agent(super::AgentFocus::Composer);
            }
            ConnectStep::EditForm { .. } => {
                self.open_agent_connect_wizard();
                return;
            }
            ConnectStep::Fetching {
                provider_id,
                base_url,
                api_key,
                protocol,
                ..
            } => {
                let mut p = TextField::default();
                p.set_text(provider_id);
                let mut b = TextField::default();
                b.set_text(base_url);
                let mut k = TextField::masked();
                k.set_text(api_key);
                wiz.step = ConnectStep::EditForm {
                    provider_id: p,
                    base_url: b,
                    api_key: k,
                    protocol: *protocol,
                    manual_model: TextField::default(),
                    focused: ConnectFormField::ApiKey,
                    error: None,
                };
            }
            ConnectStep::SelectModels {
                provider_id,
                base_url,
                api,
                api_key,
                ..
            } => {
                let mut p = TextField::default();
                p.set_text(provider_id);
                let mut b = TextField::default();
                b.set_text(base_url);
                let mut k = TextField::masked();
                k.set_text(api_key);
                wiz.step = ConnectStep::EditForm {
                    provider_id: p,
                    base_url: b,
                    api_key: k,
                    protocol: ProtocolChoice::from_wire_api(*api),
                    manual_model: TextField::default(),
                    focused: ConnectFormField::ApiKey,
                    error: None,
                };
            }
        }
        self.request_redraw();
    }

    /// 返回当前处于激活焦点的 Connect 向导单行输入框（供 `App::focused_field` 代理输入与 IME）。
    pub(crate) fn connect_focused_field_mut(&mut self) -> Option<&mut TextField> {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return None;
        };
        match &mut wiz.step {
            ConnectStep::EditForm {
                provider_id,
                base_url,
                api_key,
                manual_model,
                focused,
                ..
            } => match focused {
                ConnectFormField::ProviderId => Some(provider_id),
                ConnectFormField::BaseUrl => Some(base_url),
                ConnectFormField::ApiKey => Some(api_key),
                ConnectFormField::ManualModelId => Some(manual_model),
            },
            ConnectStep::SelectModels { filter, .. } => Some(filter),
            _ => None,
        }
    }

    /// 提交第 2 步表单：若有手填模型 ID 则走单模型补全，否则向供应商发起异步模型发现。
    pub(crate) fn submit_connect_form(&mut self) {
        let (pid, url, key, protocol, manual) = {
            let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
                return;
            };
            let ConnectStep::EditForm {
                provider_id,
                base_url,
                api_key,
                protocol,
                manual_model,
                ..
            } = &wiz.step
            else {
                return;
            };
            (
                provider_id.text().trim().to_string(),
                base_url.text().trim().to_string(),
                api_key.text().trim().to_string(),
                *protocol,
                manual_model.text().trim().to_string(),
            )
        };
        let norm_url = normalize_base_url(&url);
        if !norm_url.starts_with("http://") && !norm_url.starts_with("https://") {
            if let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal
                && let ConnectStep::EditForm { error, .. } = &mut wiz.step
            {
                *error = Some("Base URL 必须以 http:// 或 https:// 开头".into());
            }
            return;
        }
        let eff_pid = if pid.is_empty() {
            derive_provider_id_from_url(&norm_url)
        } else {
            pid
        };
        self.agent.next_connect_request_id += 1;
        let req_id = self.agent.next_connect_request_id;
        if let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal {
            wiz.request_id = req_id;
            wiz.step = ConnectStep::Fetching {
                provider_label: eff_pid.clone(),
                base_url: norm_url.clone(),
                provider_id: eff_pid.clone(),
                api_key: key.clone(),
                protocol,
            };
        }
        if let Some(host) = &self.agent.host {
            if !manual.is_empty() {
                let api = protocol.resolve(&norm_url, &eff_pid);
                let _ = host.enrich_manual_model(req_id, eff_pid, norm_url, api, manual);
            } else {
                let _ = host.fetch_connect_models(req_id, eff_pid, norm_url, key, protocol);
            }
        }
        self.request_redraw();
    }

    /// 接收后台异步拉取的模型发现结果，平滑进入第 3 步多选模型或回退编辑错误提示。
    pub(crate) fn handle_agent_connect_event(&mut self, ev: ConnectDiscoveryEvent) {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return;
        };
        match ev {
            ConnectDiscoveryEvent::Fetched { request_id, result } => {
                if request_id != wiz.request_id {
                    return;
                }
                let ConnectStep::Fetching {
                    api_key,
                    provider_id,
                    base_url,
                    protocol,
                    ..
                } = &wiz.step
                else {
                    return;
                };
                match result {
                    Ok(res) => {
                        wiz.step = ConnectStep::SelectModels {
                            provider_id: res.provider_id,
                            base_url: res.base_url,
                            api: res.api,
                            api_key: api_key.clone(),
                            models: res.models,
                            filter: TextField::default(),
                            selected_idx: 0,
                            set_default: true,
                            enriched_count: res.catalog_enriched_count,
                        };
                    }
                    Err(err) => {
                        let mut p = TextField::default();
                        p.set_text(provider_id);
                        let mut b = TextField::default();
                        b.set_text(base_url);
                        let mut k = TextField::masked();
                        k.set_text(api_key);
                        wiz.step = ConnectStep::EditForm {
                            provider_id: p,
                            base_url: b,
                            api_key: k,
                            protocol: *protocol,
                            manual_model: TextField::default(),
                            focused: ConnectFormField::ManualModelId,
                            error: Some(format!("拉取失败（可下方手动填模型 ID）：{err}")),
                        };
                    }
                }
            }
            ConnectDiscoveryEvent::ManualEnriched {
                request_id,
                provider_id,
                base_url,
                api,
                model,
            } => {
                if request_id != wiz.request_id {
                    return;
                }
                let api_key = match &wiz.step {
                    ConnectStep::Fetching { api_key, .. } => api_key.clone(),
                    _ => String::new(),
                };
                wiz.step = ConnectStep::SelectModels {
                    provider_id,
                    base_url,
                    api,
                    api_key,
                    models: vec![model],
                    filter: TextField::default(),
                    selected_idx: 0,
                    set_default: true,
                    enriched_count: 1,
                };
            }
        }
        self.request_redraw();
    }

    /// 切换选中列表里的某个模型是否纳入保存清单。
    pub(crate) fn connect_toggle_model(&mut self, filtered_pos: usize) {
        let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal else {
            return;
        };
        let ConnectStep::SelectModels { models, filter, .. } = &mut wiz.step else {
            return;
        };
        let q = filter.text().trim().to_ascii_lowercase();
        let target_idx = models
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                q.is_empty()
                    || m.id.to_ascii_lowercase().contains(&q)
                    || m.name.to_ascii_lowercase().contains(&q)
            })
            .nth(filtered_pos)
            .map(|(i, _)| i);
        if let Some(i) = target_idx {
            models[i].selected = !models[i].selected;
        }
        self.request_redraw();
    }

    /// 持久化勾选的模型至 `models.json` 并热通知内核与前端激活新模型。
    pub(crate) fn commit_connect_selection(&mut self) {
        let Some(AgentModal::Connect(wiz)) = self.agent.modal.take() else {
            return;
        };
        let ConnectStep::SelectModels {
            provider_id,
            base_url,
            api,
            api_key,
            models,
            set_default,
            ..
        } = wiz.step
        else {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            return;
        };
        let chosen: Vec<_> = models.iter().filter(|m| m.selected).cloned().collect();
        if chosen.is_empty() {
            self.agent.push_toast("未选择任何模型，已取消保存", true);
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            return;
        }
        let first_id = chosen[0].id.clone();
        let Some(models_path) = kernel_models_path() else {
            self.agent.push_toast("无法定位 models.json 配置目录", true);
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        };
        let key_opt = (!api_key.trim().is_empty()).then_some(api_key);
        let default_opt = set_default.then_some(first_id.as_str());
        match upsert_provider_models(
            &models_path,
            &provider_id,
            &base_url,
            api,
            key_opt,
            &chosen,
            default_opt,
        ) {
            Ok(_) => {
                self.agent.push_toast(
                    format!("已接入 `{provider_id}`（{} 个模型），正在切换默认模型…", chosen.len()),
                    false,
                );
                if let Some(sid) = self.agent.transcript.session_id.clone()
                    && let Some(host) = &self.agent.host
                {
                    host.send(AcpCommand::SetConfigOption {
                        session_id: sid,
                        config_id: "model".into(),
                        value: format!("{provider_id}/{first_id}"),
                    });
                }
            }
            Err(err) => {
                self.agent.push_toast(format!("保存 models.json 失败：{err}"), true);
            }
        }
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }
}
