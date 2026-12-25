//! 【Winc Agent】【本地供应商与双路由中心控制逻辑】封装打开统一路由面板、在「本地供应商 / ACP 后端」
//! 之间无缝切换、供应商增删改查、异步模型发现以及切回内置内核热重载的全套动作。

use std::path::PathBuf;

use winc_agent::acp::AcpCommand;
use winc_agent::kernel::discovery::match_score::derive_provider_id_from_url;
use winc_agent::kernel::discovery::normalize_base_url;
use winc_agent::provider_store::{
    LocalProviderModelOverrides, delete_local_provider, save_local_provider_with_overrides,
    set_default_route_to_local,
};

use super::presets::PROVIDER_PRESETS;
use super::store_path::display_models_path;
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
        let Some(models_path) = self.agent_models_path() else {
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
        self.agent.modal = Some(AgentModal::Connect(ConnectModalState::from_path(
            models_path,
        )));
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
        .or_else(|| self.agent_models_path());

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
        let settings_open = matches!(
            &self.agent.modal,
            Some(AgentModal::Connect(st))
                if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some())
        );
        if settings_open
            && !matches!(
                hit,
                ConnectHit::EditorField(
                    ConnectFormField::ModelSettingsName
                        | ConnectFormField::ModelSettingsBaseUrl
                        | ConnectFormField::ModelSettingsContextWindow
                        | ConnectFormField::ModelSettingsContextLimit
                        | ConnectFormField::ModelSettingsMaxTokens
                        | ConnectFormField::ModelSettingsCostInput
                        | ConnectFormField::ModelSettingsCostOutput
                        | ConnectFormField::ModelSettingsCostCacheRead
                        | ConnectFormField::ModelSettingsCostCacheWrite
                ) | ConnectHit::SaveModelSettings
                    | ConnectHit::CancelModelSettings
                    | ConnectHit::ToggleModelSettingsImages
                    | ConnectHit::ToggleModelSettingsReasoning
                    | ConnectHit::SetModelSettingsCacheRetention(_)
                    | ConnectHit::ToggleModelThinkingLevel(_)
                    | ConnectHit::SetModelSettingsApi(_)
            )
        {
            return;
        }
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
                    st.show_directory(ProvidersView::AddPreset);
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::OpenCustomEditor => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.open_editor(ProviderEditorState::new_custom(), hit);
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::OpenCustomWithQuery => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    let hint = st.search.text().to_owned();
                    st.open_editor(ProviderEditorState::new_custom_with_hint(&hint), hit);
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            ConnectHit::BackToList => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                    st.back();
                }
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.request_redraw();
            }
            ConnectHit::EditProvider(idx) => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(rec) = st.snapshot.providers.get(idx).cloned()
                {
                    let sole = st.snapshot.providers.len() <= 1;
                    st.open_editor(ProviderEditorState::from_existing(&rec, sole), hit);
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
                    if ed.model_settings.is_some() {
                        ed.model_settings.as_mut().unwrap().focused = field;
                    }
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
                    if ed.protocol != proto {
                        ed.protocol = proto;
                        ed.clear_test_feedback();
                    }
                    ed.error = None;
                }
                self.request_redraw();
            }
            ConnectHit::SetModelFilterMode(mode) => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.model_filter_mode = mode;
                    ed.cursor.index = 0;
                    ed.error = None;
                }
                self.request_redraw();
            }
            ConnectHit::ExpandAllModels => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.models_expanded = true;
                }
                self.request_redraw();
            }
            ConnectHit::FetchModels => self.connect_fetch_models(),
            ConnectHit::SelectAllModels => self.connect_set_visible_models_selected(true),
            ConnectHit::DeselectAllModels => self.connect_set_visible_models_selected(false),
            ConnectHit::TestConnection => self.connect_test_connection(),
            ConnectHit::AddManualModel => self.connect_add_manual_model(),
            ConnectHit::SaveModelSettings => self.connect_save_model_settings(),
            ConnectHit::CancelModelSettings => {
                if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                    && let Some(ed) = &mut st.editor
                {
                    ed.model_settings = None;
                    ed.error = None;
                    ed.focused = ConnectFormField::ModelFilter;
                }
                self.request_redraw();
            }
            ConnectHit::ToggleModelSettingsImages => self.connect_toggle_model_images(),
            ConnectHit::ToggleModelSettingsReasoning => self.connect_toggle_model_reasoning(),
            ConnectHit::SetModelSettingsCacheRetention(retention) => {
                self.connect_set_model_cache_retention(retention)
            }
            ConnectHit::ToggleModelThinkingLevel(level) => {
                self.connect_toggle_model_thinking_level(level)
            }
            ConnectHit::SetModelSettingsApi(api) => self.connect_set_model_api(api),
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
            st.open_editor(editor, ConnectHit::PickPreset(preset_idx));
        }
        self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 一键全选或全不选当前可见（含筛选过滤后）的模型列表。
    ///
    /// 参数:
    /// - `selected`: `true` 表示全选，`false` 表示全不选
    pub(crate) fn connect_set_visible_models_selected(&mut self, selected: bool) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            let affected = ed.set_visible_models_selected(selected);
            if affected > 0 {
                let sel_n = ed.selected_model_count();
                let verb = if selected {
                    "已全选"
                } else {
                    "已取消勾选"
                };
                st.status_note = Some((
                    format!("{verb}当前列表 {affected} 个模型（共已选 {sel_n} 个）"),
                    false,
                ));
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
            ed.cursor.index = filtered_pos;
            ed.focused = ConnectFormField::ModelFilter;
            ed.error = None;
            st.status_note = None;
        }
        self.request_redraw();
    }

    /// 校验并保存单页编辑器中的本地供应商；当 `activate` 为 `true` 时同步切回内置内核并激活模型。
    ///
    /// 参数:
    /// - `activate`: 保存后是否关闭面板并将当前会话路由切换至该本地供应商模型
    pub(crate) fn connect_save_editor(&mut self, activate: bool) {
        if matches!(
            &self.agent.modal,
            Some(AgentModal::Connect(st))
                if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some())
        ) {
            self.connect_save_model_settings();
            return;
        }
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
                let msg = "接口地址必须以 http:// 或 https:// 开头".to_owned();
                ed.error = Some(msg.clone());
                self.agent.push_toast(msg, true);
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
                let msg = if ed.models.is_empty() {
                    "请先点击「探测模型」或在上方手动添加至少一个模型 ID".to_owned()
                } else {
                    "请先在模型清单中勾选至少一个模型（或点击「全选」）".to_owned()
                };
                ed.error = Some(msg.clone());
                ed.focused = ConnectFormField::ManualModelId;
                self.agent.push_toast(msg, true);
                self.request_redraw();
                return;
            }
            let api = ed.protocol.resolve(&norm_url, &eff_pid);
            let key_opt = {
                let k = ed.api_key.text().trim().to_owned();
                (!k.is_empty()).then_some(k)
            };
            let first_id = chosen[0].id.clone();
            let mut overrides = LocalProviderModelOverrides::default();
            overrides.context_limits = ed
                .model_context_limits
                .iter()
                .filter(|(id, _)| chosen.iter().any(|m| m.id.eq_ignore_ascii_case(id)))
                .map(|(id, limit)| (id.clone(), *limit))
                .collect::<std::collections::HashMap<_, _>>();
            overrides.cache_retention = ed
                .model_cache_retention
                .iter()
                .filter(|(id, _)| chosen.iter().any(|m| m.id.eq_ignore_ascii_case(id)))
                .map(|(id, retention)| (id.clone(), *retention))
                .collect();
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
                overrides,
            )
        };

        let (path, orig, eff_pid, norm_url, api, key_opt, chosen, first_id, set_def, overrides) =
            save_args;
        let def_model = set_def.then_some(first_id.as_str());
        match save_local_provider_with_overrides(
            &path,
            orig.as_deref(),
            &eff_pid,
            &norm_url,
            api,
            key_opt,
            &chosen,
            def_model,
            set_def || activate,
            &overrides,
        ) {
            Ok(()) => {
                let target_spec = format!("{eff_pid}/{first_id}");
                let shown_path = display_models_path(&path);
                if activate {
                    let _ = self.close_agent_modal();
                    self.route_active_session_to_local_kernel(Some(target_spec.clone()));
                    self.agent.push_toast(
                        format!("已写入 {shown_path} 并切换至：{target_spec}"),
                        false,
                    );
                } else {
                    self.notify_builtin_reload_models(set_def.then_some(target_spec));
                    if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
                        st.reload_snapshot();
                        st.show_directory(ProvidersView::List);
                        let msg = format!(
                            "已保存 `{eff_pid}`（{} 个模型）→ {shown_path}",
                            chosen.len()
                        );
                        st.status_note = Some((msg, false));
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
                    st.show_directory(ProvidersView::List);
                    st.status_note = Some((msg, false));
                }
            }
            Ok(false) => {
                self.agent
                    .push_toast(format!("未找到本地供应商 `{id}`"), true);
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
        if let Err(err) =
            set_default_route_to_local(&path, Some(&provider_id), model_opt.as_deref())
        {
            self.agent
                .push_toast(format!("更新默认路由失败：{err}"), true);
            self.request_redraw();
            return;
        }
        let target_model = model_opt.map(|m| format!("{provider_id}/{m}"));
        let _ = self.close_agent_modal();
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

    /// 【本地供应商】【热重载内置内核模型表】同步更新宿主启动参数，并向全部存活的 `builtin`
    /// 会话广播 `__reload_models__`；若前台 `builtin` 标签仍在建连中，则挂起等待 `SessionReady` 后补发。
    ///
    /// 参数:
    /// - `target_model`: 可选立即激活的目标 `provider/model` 完整键
    pub(crate) fn notify_builtin_reload_models(&mut self, target_model: Option<String>) {
        // 1. 先同步刷新宿主与 WorkerRuntime 持有的 BuiltinLaunchConfig（确保最新 models_path 生效）
        let launch = self.agent_launch_config();
        if let Some(host) = &mut self.agent.host {
            host.set_launch(launch);
        }

        // 2. 收集全部存活的 builtin 会话（包含前台与后台驻留槽位）
        let mut live_sids: Vec<String> = Vec::new();
        let fg_is_builtin = self.active_agent_backend_id() == "builtin";
        if fg_is_builtin && let Some(sid) = self.agent.transcript.session_id.clone() {
            live_sids.push(sid);
        }
        for slot in self.agent.parallel_sessions.values() {
            if winc_agent::canonical_backend_id(&slot.backend) == "builtin"
                && let Some(sid) = &slot.transcript.session_id
                && !live_sids.iter().any(|s| s == sid)
            {
                live_sids.push(sid.clone());
            }
        }

        // 3. 向每个已就绪的 builtin 会话定向广播热重载；若前台 builtin 仍在建连则记录挂起等待补发
        let val = target_model.clone().unwrap_or_default();
        let mut dispatched_fg = false;
        if let Some(host) = &self.agent.host {
            for sid in &live_sids {
                let sent = host.send_to(
                    "builtin",
                    AcpCommand::SetConfigOption {
                        session_id: sid.clone(),
                        config_id: "__reload_models__".into(),
                        value: val.clone(),
                    },
                );
                if sent
                    && fg_is_builtin
                    && self.agent.transcript.session_id.as_deref() == Some(sid.as_str())
                {
                    dispatched_fg = true;
                }
            }
        }
        if fg_is_builtin && !dispatched_fg {
            self.agent.pending_builtin_model_reload = Some(target_model);
        } else if dispatched_fg {
            self.agent.pending_builtin_model_reload = None;
        }
    }

    /// 【供应商编辑器】【智能粘贴 curl】当焦点位于接口地址或 API Key 输入框且剪贴板内容为 `curl` 命令时，
    /// 自动解析并填充基础地址、协议、API Key 与模型；非 `curl` 文本返回 `false` 交由常规粘贴处理。
    ///
    /// 返回:
    /// - 命中并完成自动填充时返回 `true`，否则返回 `false`
    pub(crate) fn try_connect_smart_paste(&mut self) -> bool {
        let can_smart_paste = matches!(
            &self.agent.modal,
            Some(AgentModal::Connect(st))
                if st.editor.as_ref().is_some_and(|ed| matches!(
                    ed.focused,
                    ConnectFormField::BaseUrl | ConnectFormField::ApiKey
                ))
        );
        if !can_smart_paste {
            return false;
        }
        let Some(content) = self.clipboard_text() else {
            return false;
        };
        let Some(parsed) = super::smart_paste::parse_curl_snippet(&content) else {
            return false;
        };
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(ed) = &mut st.editor
        {
            let filled = ed.apply_curl_snippet(&parsed);
            if !filled.is_empty() {
                st.status_note = Some((
                    format!("已从 curl 命令自动填充：{}", filled.join("、")),
                    false,
                ));
            }
        }
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 处理本地供应商面板中的 `Enter` 提交快捷键。
    pub(crate) fn handle_agent_connect_enter(&mut self) {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
            && let Some(hit) = st.enter_action()
        {
            self.handle_agent_connect_hit(hit, 0.0, 0.0);
        }
        self.request_redraw();
    }

    /// 处理本地供应商面板中的 `Escape` 回退逻辑（优先从子页返回列表，顶层再关闭浮层）。
    ///
    /// 返回:
    /// - 若已被子视图消费返回 `true`，调用方可不再关闭整个弹窗
    pub(crate) fn handle_agent_connect_escape(&mut self) -> bool {
        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal {
            if let Some(ed) = &mut st.editor
                && ed.model_settings.take().is_some()
            {
                ed.error = None;
                ed.focused = ConnectFormField::ModelFilter;
            } else if let Some(ed) = &mut st.editor
                && ed.focused == ConnectFormField::ModelFilter
                && !ed.model_filter.text().is_empty()
            {
                ed.model_filter.set_text("");
            } else if st.editor.is_none() && !st.search.text().is_empty() {
                st.search.set_text("");
            } else if st.view != ProvidersView::List {
                st.back();
            } else {
                return false;
            }
            self.request_redraw();
            return true;
        }
        false
    }
}
