//! 【Winc Agent】【本地供应商与双路由中心控制逻辑】封装打开统一路由面板、在「本地供应商 / ACP 后端」
//! 之间无缝切换、供应商增删改查、异步模型发现以及切回内置内核热重载的全套动作。

use std::path::PathBuf;

use winc_agent::ConnectDiscoveryEvent;
use winc_agent::acp::AcpCommand;
use winc_agent::kernel::discovery::match_score::derive_provider_id_from_url;
use winc_agent::kernel::discovery::normalize_base_url;
use winc_agent::paths::kernel_models_path;
use winc_agent::provider_store::{
    delete_local_provider, save_local_provider, set_default_route_to_local,
};

use super::presets::PROVIDER_PRESETS;
use super::{
    ConnectFormField, ConnectHit, ConnectModalState, ProviderEditorState, ProvidersView,
    RouteHubTab,
};
use crate::app::agent::modals::AgentModal;
use crate::app::{App, Focus};

impl App {
    /// 打开统一「接入与路由」面板并定位在「本地供应商」页签（供 `/connect` 与顶栏入口调用）。
    pub(crate) fn open_agent_connect_wizard(&mut self) {
        self.ensure_agent_started();
        let Some(models_path) = kernel_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_connect_modal_with_path(models_path);
    }

    /// 打开统一「接入与路由」面板并根据当前活跃后端自动落位到对应路由页签（内置->本地供应商，外部->ACP 后端）。
    pub(crate) fn open_agent_route_hub(&mut self) {
        if self.active_agent_backend_id() == "builtin" {
            self.open_agent_connect_wizard();
        } else {
            self.open_agent_acp_modal();
        }
    }

    /// 使用指定 `models.json` 路径打开本地供应商管理面板（供线上与离线回归测试复用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 文件路径
    pub(crate) fn open_agent_connect_modal_with_path(&mut self, models_path: PathBuf) {
        self.agent.modal = Some(AgentModal::Connect(ConnectModalState::from_path(models_path)));
        self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 在「本地供应商」与「ACP 后端」路由页签间无缝切换并继承同一 `models.json` 路径。
    ///
    /// 参数:
    /// - `target`: 目标路由页签
    pub(crate) fn switch_agent_route_hub_tab(&mut self, target: RouteHubTab) {
        let inherited_path = match &self.agent.modal {
            Some(AgentModal::Connect(st)) => Some(st.models_path.clone()),
            Some(AgentModal::AcpConfig(st)) => Some(st.models_path.clone()),
            _ => None,
        }
        .or_else(kernel_models_path);

        let Some(path) = inherited_path else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };

        match target {
            RouteHubTab::Providers => {
                if !matches!(self.agent.modal, Some(AgentModal::Connect(_))) {
                    self.open_agent_connect_modal_with_path(path);
                }
            }
            RouteHubTab::Acp => {
                if !matches!(self.agent.modal, Some(AgentModal::AcpConfig(_))) {
                    self.open_agent_acp_modal_with_path(path);
                }
            }
        }
    }

    /// 返回当前本地供应商面板处于焦点的单行输入框引用。
    pub(crate) fn connect_focused_field_mut(&mut self) -> Option<&mut crate::field::TextField> {
        let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
            return None;
        };
        st.focused_field_mut()
    }

    /// 统一分发本地供应商与路由顶条上的全部点击事件。
    ///
    /// 参数:
    /// - `hit`: 命中的 [`ConnectHit`] 动作
    /// - `x`: 点击屏幕 X 坐标
    /// - `y`: 点击屏幕 Y 坐标
    pub(crate) fn handle_agent_connect_hit(&mut self, hit: ConnectHit, x: f32, y: f32) {
        match hit {
            ConnectHit::SwitchRouteTab(tab) => self.switch_agent_route_hub_tab(tab),
            ConnectHit::RouteToLocalKernel => self.route_active_session_to_local_kernel(None),
            ConnectHit::SearchField => {
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            ConnectHit::OpenAddPreset => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.view = ProvidersView::AddPreset;
                    st.editor = None;
                    st.search.set_text("");
                    st.scroll = 0.0;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::OpenCustomEditor => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.view = ProvidersView::Editor;
                    st.editor = Some(ProviderEditorState::new_custom());
                    st.scroll = 0.0;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::BackToList => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.view = ProvidersView::List;
                    st.editor = None;
                    st.scroll = 0.0;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.request_redraw();
            }
            ConnectHit::EditProvider(idx) => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(rec) = st.snapshot.providers.get(idx).cloned()
                {
                    let sole = st.snapshot.providers.len() <= 1;
                    st.editor = Some(ProviderEditorState::from_existing(&rec, sole));
                    st.view = ProvidersView::Editor;
                    st.scroll = 0.0;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::ActivateProvider(idx) => self.activate_local_provider_at(idx),
            ConnectHit::PickPreset(preset_idx) => self.connect_pick_preset(preset_idx),
            ConnectHit::EditorField(field) => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.focused = field;
                    ed.error = None;
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            ConnectHit::ToggleKeyVisibility => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.toggle_key_visibility();
                }
                self.request_redraw();
            }
            ConnectHit::SelectProtocol(proto) => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.protocol = proto;
                    ed.error = None;
                }
                self.request_redraw();
            }
            ConnectHit::FetchModels => self.connect_fetch_models(),
            ConnectHit::AddManualModel => self.connect_add_manual_model(),
            ConnectHit::ToggleModel(filtered_idx) => self.connect_toggle_model(filtered_idx),
            ConnectHit::ToggleSetDefault => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.set_default = !ed.set_default;
                }
                self.request_redraw();
            }
            ConnectHit::DeleteProvider => self.connect_delete_current_provider(),
            ConnectHit::SaveOnly => self.connect_save_editor(false),
            ConnectHit::SaveAndActivate => self.connect_save_editor(true),
        }
    }

    /// 选中分类预设目录中的第 `preset_idx` 项；若该预设已配置则直接打开编辑其现有条目。
    ///
    /// 参数:
    /// - `preset_idx`: `PROVIDER_PRESETS` 数组下标
    pub(crate) fn connect_pick_preset(&mut self, preset_idx: usize) {
        let Some(preset) = PROVIDER_PRESETS.get(preset_idx) else {
            return;
        };
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
            let existing = st
                .snapshot
                .providers
                .iter()
                .find(|p| p.id.eq_ignore_ascii_case(preset.id))
                .cloned();
            let editor = match existing {
                Some(rec) => {
                    let sole = st.snapshot.providers.len() <= 1;
                    ProviderEditorState::from_existing(&rec, sole)
                }
                None => ProviderEditorState::from_preset(preset),
            };
            st.editor = Some(editor);
            st.view = ProvidersView::Editor;
            st.scroll = 0.0;
            st.status_note = None;
        }
        self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 从单页编辑器向目标供应商发起异步模型发现（`/models` 探测 + 公共目录补全）。
    pub(crate) fn connect_fetch_models(&mut self) {
        let (pid, url, key, protocol) = {
            let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
                return;
            };
            let Some(ed) = &mut st.editor else {
                return;
            };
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
            ed.fetching = true;
            (eff_pid, norm_url, ed.api_key.text().trim().to_owned(), ed.protocol)
        };

        self.agent.next_connect_request_id += 1;
        let req_id = self.agent.next_connect_request_id;
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
            st.request_id = req_id;
        }
        if let Some(host) = &self.agent.host {
            let _ = host.fetch_connect_models(req_id, pid, url, key, protocol);
        } else if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            ed.fetching = false;
            ed.error = Some("后台内核尚未启动，可在下方手动输入模型 ID 添加".into());
        }
        self.request_redraw();
    }

    /// 将编辑器中手填的模型 ID 追加至勾选列表，并在后台宿主就绪时尝试异步补全上下文与能力元信息。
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

        if let Some((pid, norm_url, api, model_id)) = enrich_job
            && let Some(host) = &self.agent.host
        {
            self.agent.next_connect_request_id += 1;
            let req_id = self.agent.next_connect_request_id;
            if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                st.request_id = req_id;
            }
            let _ = host.enrich_manual_model(req_id, pid, norm_url, api, model_id);
        }
        self.request_redraw();
    }

    /// 接收后台异步返回的模型发现与单模型补全事件，平滑合入当前单页编辑器。
    ///
    /// 参数:
    /// - `ev`: 来自 `AgentHost` 的模型发现事件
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
                        let had_selected = ed.models.iter().any(|m| m.selected);
                        for mut incoming in res.models {
                            if let Some(existing) = ed
                                .models
                                .iter_mut()
                                .find(|m| m.id.eq_ignore_ascii_case(&incoming.id))
                            {
                                let keep_sel = existing.selected;
                                *existing = incoming;
                                existing.selected = keep_sel;
                            } else {
                                if had_selected {
                                    incoming.selected = false;
                                }
                                ed.models.push(incoming);
                            }
                        }
                        ed.enriched_count = res.catalog_enriched_count;
                        ed.error = None;
                        st.status_note = Some((
                            format!(
                                "已探测到 {} 个模型（目录补全 {} 个）",
                                ed.models.len(),
                                res.catalog_enriched_count
                            ),
                            false,
                        ));
                    }
                    Err(err) => {
                        ed.error = Some(format!("探测失败（可在下方手动填模型 ID）：{err}"));
                        ed.focused = ConnectFormField::ManualModelId;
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
                    let keep_sel = existing.selected;
                    *existing = model;
                    existing.selected = keep_sel;
                } else {
                    ed.models.push(model);
                }
            }
        }
        self.request_redraw();
    }

    /// 切换筛选后模型列表中第 `filtered_pos` 项的勾选状态。
    pub(crate) fn connect_toggle_model(&mut self, filtered_pos: usize) {
        let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
            return;
        };
        let Some(ed) = &mut st.editor else {
            return;
        };
        let indices = ed.filtered_model_indices();
        if let Some(&orig) = indices.get(filtered_pos)
            && let Some(m) = ed.models.get_mut(orig)
        {
            m.selected = !m.selected;
        }
        self.request_redraw();
    }

    /// 校验并保存单页编辑器中的本地供应商；当 `activate` 为 `true` 时同步切回内置内核并激活模型。
    ///
    /// 参数:
    /// - `activate`: 保存后是否关闭面板并将当前会话路由切换至该本地供应商模型
    pub(crate) fn connect_save_editor(&mut self, activate: bool) {
        let save_args = {
            let Some(AgentModal::Connect(st)) = &mut self.agent.modal else {
                return;
            };
            let Some(ed) = &mut st.editor else {
                return;
            };
            // 1. 若用户在手填框中尚未点击「+ 添加」，保存前自动吸收进去避免漏存
            let _ = ed.absorb_manual_models();

            let norm_url = normalize_base_url(ed.base_url.text().trim());
            if !norm_url.starts_with("http://") && !norm_url.starts_with("https://") {
                ed.error = Some("接口地址必须以 http:// 或 https:// 开头".into());
                self.request_redraw();
                return;
            }
            let raw_pid = ed.provider_id.text().trim().to_owned();
            let eff_pid = if raw_pid.is_empty() {
                derive_provider_id_from_url(&norm_url)
            } else {
                raw_pid
            };
            let chosen: Vec<_> = ed.models.iter().filter(|m| m.selected).cloned().collect();
            if chosen.is_empty() {
                ed.error = Some("请先点击「探测模型」或在下方添加至少一个模型 ID".into());
                ed.focused = ConnectFormField::ManualModelId;
                self.request_redraw();
                return;
            }
            let api = ed.protocol.resolve(&norm_url, &eff_pid);
            let key_opt = {
                let k = ed.api_key.text().trim().to_owned();
                (!k.is_empty()).then_some(k)
            };
            let first_id = chosen[0].id.clone();
            let set_def = ed.set_default;
            let orig = ed.original_id.clone();
            (
                st.models_path.clone(),
                orig,
                eff_pid,
                norm_url,
                api,
                key_opt,
                chosen,
                first_id,
                set_def,
            )
        };

        let (path, orig, eff_pid, norm_url, api, key_opt, chosen, first_id, set_def) = save_args;
        let def_model = set_def.then_some(first_id.as_str());
        match save_local_provider(
            &path,
            orig.as_deref(),
            &eff_pid,
            &norm_url,
            api,
            key_opt,
            &chosen,
            def_model,
            set_def || activate,
        ) {
            Ok(()) => {
                let target_spec = format!("{eff_pid}/{first_id}");
                if activate {
                    self.agent.modal = None;
                    self.focus = Focus::Agent(crate::app::AgentFocus::Composer);
                    self.route_active_session_to_local_kernel(Some(target_spec.clone()));
                    self.agent.push_toast(
                        format!("已保存并切换路由至本地供应商：{target_spec}"),
                        false,
                    );
                } else {
                    self.notify_builtin_reload_models(set_def.then_some(target_spec));
                    if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                        st.reload_snapshot();
                        st.view = ProvidersView::List;
                        st.editor = None;
                        st.scroll = 0.0;
                        let msg = format!("已保存本地供应商 `{eff_pid}`（{} 个模型）", chosen.len());
                        st.status_note = Some((msg.clone(), false));
                        self.agent.push_toast(msg, false);
                    }
                }
            }
            Err(err) => {
                let msg = format!("保存 models.json 失败：{err}");
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.error = Some(msg.clone());
                }
                self.agent.push_toast(msg, true);
            }
        }
        self.request_redraw();
    }

    /// 删除单页编辑器中正在编辑的已保存本地供应商并刷新快照。
    pub(crate) fn connect_delete_current_provider(&mut self) {
        let target = match &self.agent.modal {
            Some(AgentModal::Connect(st)) => st
                .editor
                .as_ref()
                .and_then(|ed| ed.original_id.clone())
                .map(|id| (st.models_path.clone(), id)),
            _ => None,
        };
        let Some((path, id)) = target else {
            return;
        };
        match delete_local_provider(&path, &id) {
            Ok(true) => {
                self.notify_builtin_reload_models(None);
                let msg = format!("已移除本地供应商 `{id}`");
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.reload_snapshot();
                    st.view = ProvidersView::List;
                    st.editor = None;
                    st.scroll = 0.0;
                    st.status_note = Some((msg.clone(), false));
                }
                self.agent.push_toast(msg, false);
            }
            Ok(false) => {
                self.agent.push_toast(format!("未找到本地供应商 `{id}`"), true);
            }
            Err(err) => {
                let msg = format!("删除供应商失败：{err}");
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.error = Some(msg.clone());
                }
                self.agent.push_toast(msg, true);
            }
        }
        self.request_redraw();
    }

    /// 从列表一键启用第 `idx` 个已配置本地供应商，切换默认路由与当前会话至内置内核对应模型。
    ///
    /// 参数:
    /// - `idx`: `snapshot.providers` 中的供应商下标
    pub(crate) fn activate_local_provider_at(&mut self, idx: usize) {
        let info = match &self.agent.modal {
            Some(AgentModal::Connect(st)) => st.snapshot.providers.get(idx).map(|rec| {
                let model = rec
                    .default_model
                    .clone()
                    .or_else(|| rec.models.first().map(|m| m.id.clone()));
                (st.models_path.clone(), rec.id.clone(), model)
            }),
            _ => None,
        };
        let Some((path, provider_id, model_opt)) = info else {
            return;
        };
        if let Err(err) = set_default_route_to_local(&path, Some(&provider_id), model_opt.as_deref())
        {
            self.agent.push_toast(format!("更新默认路由失败：{err}"), true);
            self.request_redraw();
            return;
        }
        let target_model = model_opt.map(|m| format!("{provider_id}/{m}"));
        self.agent.modal = None;
        self.focus = Focus::Agent(crate::app::AgentFocus::Composer);
        self.route_active_session_to_local_kernel(target_model.clone());
        let label = target_model.unwrap_or(provider_id);
        self.agent
            .push_toast(format!("已路由至本地供应商：{label}"), false);
        self.request_redraw();
    }

    /// 将当前会话路由切回内置本地供应商内核（`builtin`），并可选热重载并激活目标 `provider/model`。
    ///
    /// 参数:
    /// - `target_model`: 可选待激活的 `provider/model` 完整键
    pub(crate) fn route_active_session_to_local_kernel(&mut self, target_model: Option<String>) {
        if self.active_agent_backend_id() != "builtin" {
            self.switch_agent_backend("builtin");
        }
        self.notify_builtin_reload_models(target_model);
    }

    /// 通知内置内核热重载 `models.json` 并可选立即切换激活模型。
    fn notify_builtin_reload_models(&self, target_model: Option<String>) {
        if self.active_agent_backend_id() != "builtin" {
            return;
        }
        if let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
        {
            host.send(AcpCommand::SetConfigOption {
                session_id: sid,
                config_id: "__reload_models__".into(),
                value: target_model.unwrap_or_default(),
            });
        }
    }

    /// 处理本地供应商面板中的 `Enter` 提交快捷键。
    pub(crate) fn handle_agent_connect_enter(&mut self) {
        let action = match &self.agent.modal {
            Some(AgentModal::Connect(st)) => match st.view {
                ProvidersView::Editor => st.editor.as_ref().map(|ed| match ed.focused {
                    ConnectFormField::ManualModelId if !ed.manual_model.text().trim().is_empty() => {
                        ConnectHit::AddManualModel
                    }
                    _ if ed.selected_model_count() == 0 && ed.manual_model.text().trim().is_empty() => {
                        ConnectHit::FetchModels
                    }
                    _ => ConnectHit::SaveAndActivate,
                }),
                ProvidersView::List | ProvidersView::AddPreset => None,
            },
            _ => None,
        };
        if let Some(hit) = action {
            self.handle_agent_connect_hit(hit, 0.0, 0.0);
        }
    }

    /// 处理本地供应商面板中的 `Escape` 回退逻辑（优先从子页返回列表，顶层再关闭浮层）。
    ///
    /// 返回:
    /// - 若已被子视图消费返回 `true`，调用方可不再关闭整个弹窗
    pub(crate) fn handle_agent_connect_escape(&mut self) -> bool {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && st.view != ProvidersView::List
        {
            st.view = ProvidersView::List;
            st.editor = None;
            st.scroll = 0.0;
            st.status_note = None;
            self.request_redraw();
            return true;
        }
        false
    }
}
