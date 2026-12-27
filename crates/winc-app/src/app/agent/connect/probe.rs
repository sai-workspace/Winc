//! 【Winc Agent】【供应商异步探测与端到端连接测试控制层】封装 `/models` 列表拉取、
//! 手工模型元数据补全与单模型推理连通性测试的派发及异步结果合入逻辑。
//!
//! 关键策略：
//! 1. 首次或新增探测到的模型一律默认不勾选（`selected = false`），编辑已有供应商时保留已保存项勾选态；
//! 2. 发起探测或连接测试前自动确保 `AgentHost` 已创建，避免在后台内核尚未启动时误报失败；
//! 3. 模型探测与连接测试使用各自独立的请求序号，避免并行触发时互相覆盖回包。

use winc_agent::ConnectDiscoveryEvent;
use winc_agent::kernel::discovery::match_score::derive_provider_id_from_url;
use winc_agent::kernel::discovery::normalize_base_url;

use super::ConnectFormField;
use crate::app::App;
use crate::app::agent::modals::AgentModal;

impl App {
    /// 【本地供应商】【异步探测模型】向目标供应商发起 `/models` 模型列表探测与公开目录元信息补全。
    pub(crate) fn connect_fetch_models(&mut self) {
        let (pid, url, key, protocol, request) = {
            let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
                return;
            };
            let Some(ed) = &mut st.editor else {
                return;
            };
            // 1. 校验并规范化接口地址，供应商 ID 留空时从主机名自动推导
            let raw_url = ed.base_url.text().trim().to_owned();
            let norm_url = normalize_base_url(&raw_url);
            if !norm_url.starts_with("http://") && !norm_url.starts_with("https://") {
                ed.error = Some("接口地址必须以 http:// 或 https:// 开头".into());
                self.request_redraw();
                return;
            }
            let raw_pid = ed.provider_id.text().trim().to_owned();
            let eff_pid = if raw_pid.is_empty() {
                let derived = derive_provider_id_from_url(&norm_url);
                ed.provider_id.set_text(&derived);
                derived
            } else {
                raw_pid
            };
            ed.error = None;
            let Some(request) = ed.provider_request() else {
                self.request_redraw();
                return;
            };
            ed.fetching = true;
            (
                eff_pid,
                norm_url,
                ed.api_key.text().trim().to_owned(),
                ed.protocol,
                request.resolved(),
            )
        };

        // 2. 确保宿主运行环境存在后派发异步探测任务
        self.ensure_agent_host_only();
        self.agent.next_connect_request_id += 1;
        let req_id = self.agent.next_connect_request_id;
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
            st.request_id = req_id;
        }
        if let Some(host) = &self.agent.host {
            if let Err(err) = host.fetch_connect_models(req_id, pid, url, key, protocol, request)
                && let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                && let Some(ed) = &mut st.editor
            {
                ed.fetching = false;
                ed.error = Some(format!("启动模型探测任务失败：{err}"));
            }
        } else if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            ed.fetching = false;
            ed.error = Some("后台异步运行时不可用，可在下方手动输入模型 ID 添加".into());
        }
        self.request_redraw();
    }

    /// 【本地供应商】【手动添加模型】将编辑器中手填的模型 ID 追加至勾选列表并尝试异步补全元数据。
    pub(crate) fn connect_add_manual_model(&mut self) {
        let enrich_job = {
            let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
                return;
            };
            let Some(ed) = &mut st.editor else {
                return;
            };
            let added = ed.absorb_manual_models();
            if added.is_empty() {
                ed.error = Some("请输入至少一个模型 ID（支持逗号分隔）".into());
                self.request_redraw();
                return;
            }
            let norm_url = normalize_base_url(ed.base_url.text().trim());
            let pid = {
                let raw = ed.provider_id.text().trim();
                if raw.is_empty() {
                    derive_provider_id_from_url(&norm_url)
                } else {
                    raw.to_owned()
                }
            };
            let api = ed.protocol.resolve(&norm_url, &pid);
            (added.len() == 1 && !norm_url.is_empty())
                .then(|| (pid, norm_url, api, added[0].clone()))
        };

        if let Some((pid, norm_url, api, model_id)) = enrich_job {
            self.ensure_agent_host_only();
            if let Some(host) = &self.agent.host {
                self.agent.next_connect_request_id += 1;
                let req_id = self.agent.next_connect_request_id;
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.request_id = req_id;
                }
                let _ = host.enrich_manual_model(req_id, pid, norm_url, api, model_id);
            }
        }
        self.request_redraw();
    }

    /// 【本地供应商】【发起连接测试】选取当前已勾选、手填或已探测的首个模型，异步执行一次真实推理连通测试。
    pub(crate) fn connect_test_connection(&mut self) {
        self.connect_test_target(None);
    }

    /// 【本地供应商】【测试单个模型】直接以胶囊右键指定的模型执行连接测试。
    pub(crate) fn connect_test_model(&mut self, model_id: &str) {
        self.connect_test_target(Some(model_id));
    }

    fn connect_test_target(&mut self, requested_model: Option<&str>) {
        let job = {
            let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
                return;
            };
            let Some(ed) = &mut st.editor else {
                return;
            };
            // 1. 校验基础地址与目标测试模型
            let raw_url = ed.base_url.text().trim().to_owned();
            let norm_url = normalize_base_url(&raw_url);
            if !norm_url.starts_with("http://") && !norm_url.starts_with("https://") {
                ed.error = Some("接口地址必须以 http:// 或 https:// 开头".into());
                ed.test_feedback = None;
                self.request_redraw();
                return;
            }
            let raw_pid = ed.provider_id.text().trim().to_owned();
            let eff_pid = if raw_pid.is_empty() {
                derive_provider_id_from_url(&norm_url)
            } else {
                raw_pid
            };
            let resolved = if let Some(requested) = requested_model {
                ed.models.iter().find(|m| m.id == requested).map(|m| {
                    (
                        m.id.clone(),
                        m.api
                            .unwrap_or_else(|| ed.protocol.resolve(&norm_url, &eff_pid)),
                        m.base_url
                            .as_deref()
                            .filter(|url| !url.trim().is_empty())
                            .unwrap_or(&norm_url)
                            .to_owned(),
                    )
                })
            } else {
                ed.resolve_test_target(&norm_url, &eff_pid)
            };
            let Some((model_id, api, target_url)) = resolved else {
                ed.error = None;
                ed.test_feedback = Some((
                    "请先探测模型、勾选模型或在上方输入模型 ID 后再测试连接".into(),
                    true,
                ));
                ed.focused = ConnectFormField::ManualModelId;
                self.request_redraw();
                return;
            };
            ed.error = None;
            let Some(provider) = ed.provider_request() else {
                self.request_redraw();
                return;
            };
            let request = ed
                .model_requests
                .get(&model_id.to_ascii_lowercase())
                .map_or_else(
                    || provider.resolved(),
                    |overrides| provider.merged(overrides).resolved(),
                );
            ed.testing = true;
            ed.test_feedback = Some((
                format!("正在测试模型 {model_id} ({})…", api.as_str()),
                false,
            ));
            (
                eff_pid,
                target_url,
                ed.api_key.text().trim().to_owned(),
                api,
                model_id,
                request,
            )
        };

        // 2. 分配独立测试请求序号并交由后台 Tokio 运行时执行端到端探测
        self.ensure_agent_host_only();
        self.agent.next_connect_request_id += 1;
        let req_id = self.agent.next_connect_request_id;
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            ed.test_request_id = req_id;
        }
        let (pid, url, key, api, model_id, request) = job;
        if let Some(host) = &self.agent.host {
            if let Err(err) = host.test_connect_model(req_id, pid, url, key, api, model_id, request)
                && let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                && let Some(ed) = &mut st.editor
            {
                ed.testing = false;
                ed.test_feedback = Some((format!("启动连接测试失败：{err}"), true));
            }
        } else if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            ed.testing = false;
            ed.test_feedback = Some(("后台异步运行时不可用，无法执行连接测试".into(), true));
        }
        self.request_redraw();
    }

    /// 【本地供应商】【处理异步事件】接收后台返回的模型发现、元数据补全与连接测试结果并刷新编辑器。
    ///
    /// 参数:
    /// - `ev`: 来自 `AgentHost` 的模型发现/测试事件
    pub(crate) fn handle_agent_connect_event(&mut self, ev: ConnectDiscoveryEvent) {
        let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
            return;
        };
        let Some(ed) = &mut st.editor else {
            return;
        };
        match ev {
            ConnectDiscoveryEvent::Fetched { request_id, result } => {
                if request_id != st.request_id {
                    return;
                }
                ed.fetching = false;
                match result {
                    Ok(res) => {
                        // 1. 合入探测结果：已有模型保留原勾选态，所有新探测模型一律默认不选
                        for mut incoming in res.models {
                            if let Some(existing) = ed
                                .models
                                .iter_mut()
                                .find(|m| m.id.eq_ignore_ascii_case(&incoming.id))
                            {
                                let preserve_settings = ed
                                    .model_settings_overrides
                                    .contains(&existing.id.to_ascii_lowercase());
                                super::model_settings::merge_discovered_model(
                                    existing,
                                    incoming,
                                    preserve_settings,
                                );
                            } else {
                                incoming.selected = false;
                                ed.models.push(incoming);
                            }
                        }
                        ed.enriched_count = res.catalog_enriched_count;
                        if ed.model_settings.is_none()
                            && !matches!(ed.focused, ConnectFormField::Request(_))
                            && !ed.models.is_empty()
                            && ed.manual_model.text().is_empty()
                        {
                            ed.focused = ConnectFormField::ModelFilter;
                            ed.cursor.reveal = true;
                        }
                        ed.error = None;
                        let sel_n = ed.selected_model_count();
                        let summary = if sel_n == 0 {
                            format!(
                                "已探测到 {} 个模型（目录补全 {} 个），默认未勾选，请按需勾选或点击「全选」",
                                ed.models.len(),
                                res.catalog_enriched_count
                            )
                        } else {
                            format!(
                                "已探测到 {} 个模型（目录补全 {} 个，当前已选 {} 个）",
                                ed.models.len(),
                                res.catalog_enriched_count,
                                sel_n
                            )
                        };
                        st.status_note = Some((summary, false));
                    }
                    Err(err) => {
                        ed.error = Some(format!("探测失败（可在下方手动填模型 ID）：{err}"));
                        if ed.model_settings.is_none() {
                            ed.focused = ConnectFormField::ManualModelId;
                        }
                    }
                }
            }
            ConnectDiscoveryEvent::ManualEnriched {
                request_id, model, ..
            } => {
                if request_id != st.request_id {
                    return;
                }
                if let Some(existing) = ed
                    .models
                    .iter_mut()
                    .find(|m| m.id.eq_ignore_ascii_case(&model.id))
                {
                    let preserve_settings = ed
                        .model_settings_overrides
                        .contains(&existing.id.to_ascii_lowercase());
                    super::model_settings::merge_discovered_model(
                        existing,
                        model,
                        preserve_settings,
                    );
                } else {
                    ed.models.push(model);
                }
            }
            ConnectDiscoveryEvent::Tested { request_id, result } => {
                if request_id != ed.test_request_id {
                    return;
                }
                ed.testing = false;
                match result {
                    Ok(info) => {
                        ed.error = None;
                        ed.test_feedback = Some((
                            format!(
                                "连接成功 · {} [{}] · {}ms · 回复：{}",
                                info.model_id,
                                info.api.as_str(),
                                info.latency_ms,
                                info.reply_preview
                            ),
                            false,
                        ));
                    }
                    Err(err) => {
                        ed.test_feedback = Some((format!("连接测试失败：{err}"), true));
                    }
                }
            }
        }
        self.request_redraw();
    }
}
