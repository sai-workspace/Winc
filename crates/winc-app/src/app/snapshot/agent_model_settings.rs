//! 【Winc Agent】【模型设置路由测试】在离屏窗口中验证父子页切换、交互和草稿隔离。

use super::*;
use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::{ConnectFormField as Field, SettingsAgentSubpage};
use winc_agent::kernel::ai::{CacheRetention, ModelCost, ThinkingLevel};

const ID: &str = "studio/reasoner-32b-instruct-2026-09-18";

/// 【Winc Agent】【测试数据】从 app 取得当前接入与路由状态，未进入路由时测试失败。
fn route(app: &mut App) -> &mut ConnectModalState {
    let Some(AgentModal::Connect(state)) = &mut app.agent.modal else {
        panic!("接入窗口不应关闭");
    };
    state
}

/// 【Winc Agent】【测试数据】返回 app 内仍处于编辑状态的模型子页。
fn draft(app: &mut App) -> &mut ModelSettingsState {
    route(app)
        .editor
        .as_mut()
        .unwrap()
        .model_settings
        .as_mut()
        .expect("应停留在模型子页")
}

/// 【Winc Agent】【测试数据】在 app 的离线供应商下添加同名模型，返回父页实际使用的容器矩形。
fn prepare_editor(app: &mut App) -> Rect {
    route(app).search.set_text("ollama");
    app.handle_agent_connect_enter();
    let ed = route(app).editor.as_mut().unwrap();
    ed.model_filter.set_text("reasoner");
    ed.focused = Field::ModelFilter;
    ed.models = [ID, "studio/reasoner-32b-instruct-2026-04-02"]
        .into_iter()
        .map(|id| DiscoveredModel {
            id: id.into(),
            name: "Reasoner 32B".into(),
            reasoning: true,
            supports_images: true,
            thinking_levels: vec![
                ThinkingLevel::Low,
                ThinkingLevel::Medium,
                ThinkingLevel::High,
            ],
            api: Some(WireApi::OpenAiResponses),
            context_window: 128_000,
            max_tokens: 16_384,
            cost: ModelCost {
                input: 0.8,
                output: 3.2,
                cache_read: 0.08,
                cache_write: 1.0,
            },
            ..Default::default()
        })
        .collect();
    ed.models[1].selected = true;
    ed.model_cache_retention
        .insert(ID.into(), Some(CacheRetention::Short));
    paint(app);
    app.hits.agent.modal_card.unwrap()
}

/// 【Winc Agent】【命中测试】返回 app 当前帧内指定 action 的可见区域。
fn hit(app: &App, action: ConnectHit) -> Rect {
    app.hits
        .agent
        .hit_rect(AgentHit::Connect(action))
        .unwrap_or_else(|| panic!("缺少命中区域 {action:?}"))
}

/// 【Winc Agent】【命中测试】返回 rect 的中心点。
fn middle(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 【Winc Agent】【命中测试】在 app 内点击 action 对应控件并重绘。无返回值。
fn press(app: &mut App, action: ConnectHit) {
    let point = middle(hit(app, action));
    click(app, point);
    paint(app);
}

/// 【Winc Agent】【模型路由】验证同一容器内的返回、空白点击、取消与多选应用，无外部输入输出。
#[test]
fn child_reuses_card_and_applies_only_to_parent_draft() {
    let (mut app, dir) = build_route_test_app("model-route", false);
    let path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(path.clone());
    let card = prepare_editor(&mut app);
    maybe_save_shot(&mut app, "model-provider");
    let parent_address = route(&mut app)
        .editor
        .as_ref()
        .unwrap()
        .base_url
        .text()
        .to_owned();
    app.connect_open_model_settings(ID);
    maybe_save_shot(&mut app, "model-light");
    assert_eq!(app.hits.agent.modal_card, Some(card));
    assert_eq!(app.hits.agent.modal_scrollbar_track.h, 0.0);
    assert!(app.hits.agent.hit_rect(AgentHit::ModalClose).is_some());
    let name = hit(&app, ConnectHit::EditorField(Field::ModelSettingsName));
    let address = hit(&app, ConnectHit::EditorField(Field::ModelSettingsBaseUrl));
    assert!(name.h >= 30.0 && address.w > name.w);
    assert_eq!(name.y, hit(&app, ConnectHit::CopyModelSettingsId).y);

    // 1. 【Winc Agent】【模型设置输入】右键精确定位子页输入框，不能切换到背后的供应商地址
    let (x, y) = middle(address);
    assert!(matches!(
        app.agent_context_target(x, y),
        Some(
            crate::app::agent::context_menu::AgentMenuTarget::InputField(
                crate::app::AgentFocus::Modal
            )
        )
    ));
    assert_eq!(draft(&mut app).focused, Field::ModelSettingsBaseUrl);
    assert_eq!(
        route(&mut app).editor.as_ref().unwrap().focused,
        Field::ModelFilter
    );
    let (x, y) = middle(hit(&app, ConnectHit::CopyModelSettingsId));
    app.on_mouse_move(x, y);
    assert!(app.pointer.hover.has_tooltip() && app.overlays.tooltip.since.is_some());
    app.overlays.tooltip.since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    paint(&mut app);
    assert!(
        app.overlays
            .tooltip
            .last
            .borrow()
            .as_ref()
            .unwrap()
            .1
            .contains(ID)
    );

    // 2. 【Winc Agent】【模型路由】点击空白无操作，点击标题中的供应商只丢弃子页草稿
    draft(&mut app).name.set_text("discard");
    click(&mut app, (card.x + 4.0, card.y + 70.0));
    assert_eq!(draft(&mut app).name.text(), "discard");
    let back = app
        .hits
        .agent
        .regions
        .iter()
        .find(|(r, h)| *h == AgentHit::Connect(ConnectHit::CancelModelSettings) && r.y < name.y)
        .unwrap()
        .0;
    click(&mut app, middle(back));
    paint(&mut app);
    let ed = route(&mut app).editor.as_ref().unwrap();
    assert!(ed.model_settings.is_none());
    assert_eq!(ed.models[0].name, "Reasoner 32B");
    assert!(ed.models[1].selected);
    assert_eq!(ed.base_url.text(), parent_address);
    assert_eq!(ed.model_filter.text(), "reasoner");
    assert_eq!(app.hits.agent.modal_card, Some(card));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::SaveModelSettings))
            .is_none()
    );

    // 3. 【Winc Agent】【模型路由】取消、应用和父级保存相互独立
    app.connect_open_model_settings(ID);
    paint(&mut app);
    press(&mut app, ConnectHit::CancelModelSettings);
    assert!(
        route(&mut app)
            .editor
            .as_ref()
            .unwrap()
            .model_settings
            .is_none()
    );
    app.connect_open_model_settings(ID);
    paint(&mut app);
    press(&mut app, ConnectHit::CopyModelSettingsId);
    assert_eq!(app.clipboard.copied.as_deref(), Some(ID));
    press(&mut app, ConnectHit::ToggleModelSettingsReasoning);
    assert!(draft(&mut app).thinking_levels.is_empty());
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ToggleModelThinkingLevel(
                ThinkingLevel::Max
            )))
            .is_none()
    );
    press(&mut app, ConnectHit::ToggleModelSettingsReasoning);
    for level in [ThinkingLevel::Low, ThinkingLevel::Max] {
        press(&mut app, ConnectHit::ToggleModelThinkingLevel(level));
    }
    press(
        &mut app,
        ConnectHit::SetModelSettingsApi(Some(WireApi::AnthropicMessages)),
    );
    draft(&mut app).name.set_text("Reasoner Custom");
    press(&mut app, ConnectHit::SaveModelSettings);
    let ed = route(&mut app).editor.as_ref().unwrap();
    assert!(ed.model_settings.is_none());
    assert_eq!(ed.models[0].name, "Reasoner Custom");
    assert_eq!(
        ed.models[0].thinking_levels,
        [ThinkingLevel::Low, ThinkingLevel::Max]
    );
    assert_eq!(ed.models[0].api, Some(WireApi::AnthropicMessages));
    assert_eq!(ed.models[1].name, "Reasoner 32B");
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【模型设置滚动】验证窄窗口的字段顺序、裁剪和独立滚动，无外部输入输出。
#[test]
fn narrow_child_scroll_and_focus_do_not_move_the_parent() {
    let (mut app, dir) = build_route_test_app("model-scroll", true);
    app.open_agent_connect_modal_with_path(dir.join("models.json"));
    prepare_editor(&mut app);
    app.connect_open_model_settings(ID);
    maybe_save_shot(&mut app, "model-dark");
    app.frame.renderer = Some(offscreen(&app, (380.0, 508.0), SCALE));
    let long_id = format!(
        "studio/reasoner-32b-instruct-{}-2026-09-18",
        "extended-".repeat(4)
    );
    draft(&mut app).model_id.clone_from(&long_id);
    maybe_save_shot(&mut app, "model-narrow-top");
    let track = app.hits.agent.modal_scrollbar_track;
    assert!(track.h > 0.0);
    let apply = hit(&app, ConnectHit::SaveModelSettings);
    press(&mut app, ConnectHit::CopyModelSettingsId);
    assert_eq!(app.clipboard.copied.as_deref(), Some(long_id.as_str()));
    app.agent.toast = None;
    let st = route(&mut app);
    st.scroll = 90.0;
    let ed = st.editor.as_mut().unwrap();
    ed.cursor.reveal = false;
    assert!(!app.step_agent_modal_cursor(1));

    // 1. 【Winc Agent】【焦点定位】正向和反向切换都应将实际编辑框完整滚入可见区
    for backward in [false, true] {
        for i in 1..=ModelSettingsState::FIELDS.len() {
            let n = ModelSettingsState::FIELDS.len();
            let expected = ModelSettingsState::FIELDS[if backward { n - i } else { i % n }];
            route(&mut app)
                .editor
                .as_mut()
                .unwrap()
                .step_focus(backward);
            paint(&mut app);
            assert_eq!(draft(&mut app).focused, expected);
            let input = hit(&app, ConnectHit::EditorField(expected));
            assert!(input.h >= 30.0 && input.y >= track.y && input.bottom() <= track.bottom());
        }
    }
    // 2. 【Winc Agent】【独立滚动】操作滚轮和滚动条时仅子页滚动，已移出视口的字段不能响应点击
    app.on_mouse_move(track.x - 40.0, track.y + 40.0);
    app.on_wheel_event(
        MouseScrollDelta::LineDelta(0.0, -1.0),
        winit::event::TouchPhase::Moved,
    );
    paint(&mut app);
    assert!(draft(&mut app).scroll > 0.0);
    app.drag_agent_modal_scrollbar(track.bottom(), 0.0);
    maybe_save_shot(&mut app, "model-narrow-bottom");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::EditorField(
                Field::ModelSettingsName
            )))
            .is_none()
    );
    assert_eq!(draft(&mut app).name.view.area, Rect::default());
    let last = hit(
        &app,
        ConnectHit::ToggleModelThinkingLevel(ThinkingLevel::Max),
    );
    assert!(last.bottom() < apply.y && last.h >= 24.0);
    assert_eq!(hit(&app, ConnectHit::SaveModelSettings), apply);
    assert!(app.handle_agent_connect_escape());
    let st = route(&mut app);
    assert_eq!(st.scroll, 90.0);
    let ed = st.editor.as_ref().unwrap();
    assert!(!ed.cursor.reveal && ed.model_settings.is_none());
    assert_eq!(ed.model_filter.text(), "reasoner");
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【表单校验】校验失败时定位输入框，保持父页和其他字段不变，无外部输入输出。
#[test]
fn invalid_fields_keep_child_open_and_reveal_the_error() {
    let (mut app, dir) = build_route_test_app("model-validation", false);
    app.open_agent_connect_modal_with_path(dir.join("models.json"));
    prepare_editor(&mut app);
    app.connect_open_model_settings(ID);
    app.frame.renderer = Some(offscreen(&app, (380.0, 460.0), SCALE));
    draft(&mut app).name.set_text("Modified");
    for (field, bad, good) in [
        (Field::ModelSettingsBaseUrl, "not a URL", ""),
        (Field::ModelSettingsContextWindow, "0", "120000"),
        (Field::ModelSettingsMaxTokens, "4294967296", "8192"),
        (Field::ModelSettingsCostInput, "-1", "0.25"),
        (Field::ModelSettingsCostCacheWrite, "NaN", "0"),
    ] {
        draft(&mut app).field_mut(field).set_text(bad);
        app.handle_agent_connect_enter();
        paint(&mut app);
        let settings = draft(&mut app);
        assert_eq!(settings.focused, field);
        assert_eq!(settings.error.as_ref().unwrap().0, field);
        assert_eq!(settings.name.text(), "Modified");
        let input = hit(&app, ConnectHit::EditorField(field));
        assert_eq!(input.h, 32.0);
        assert!(input.bottom() < hit(&app, ConnectHit::SaveModelSettings).y);
        if field == Field::ModelSettingsCostInput {
            maybe_save_shot(&mut app, "model-invalid-price");
        }
        let ed = route(&mut app).editor.as_ref().unwrap();
        assert_eq!(ed.models[0].name, "Reasoner 32B");
        assert!(ed.error.is_none());
        app.connect_focused_field_mut().unwrap().set_text(good);
        app.on_agent_field_edited(crate::app::AgentFocus::Modal);
        assert!(draft(&mut app).error.is_none());
    }
    app.handle_agent_connect_enter();
    assert_eq!(
        route(&mut app).editor.as_ref().unwrap().models[0].name,
        "Modified"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【设置内嵌】外层箭头在模型子页只返回供应商编辑器，无外部输入输出。
#[test]
fn embedded_settings_back_returns_to_provider() {
    let dir = sample_folder("model-settings-embedded");
    let mut app = app_with(&dir, false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    app.enter_settings_agent_subpage(SettingsAgentSubpage::RouteHub);
    app.open_agent_connect_modal_with_path(dir.join("models.json"));
    let card = prepare_editor(&mut app);
    app.connect_open_model_settings(ID);
    maybe_save_shot(&mut app, "model-embedded");
    assert_eq!(app.hits.agent.modal_card, Some(card));
    assert!(app.hits.agent.hit_rect(AgentHit::ModalClose).is_none());
    assert_eq!(app.hits.agent.settings_back_rects.len(), 3);
    assert_eq!(app.hits.agent.modal_scrollbar_track.h, 0.0);
    let last = hit(
        &app,
        ConnectHit::ToggleModelThinkingLevel(ThinkingLevel::Max),
    );
    assert!(last.h >= 24.0 && last.bottom() < hit(&app, ConnectHit::SaveModelSettings).y);
    let back = middle(app.hits.agent.settings_back_rects[0]);
    let ai = middle(app.hits.agent.settings_back_rects[1]);
    let provider = middle(app.hits.agent.settings_back_rects[2]);
    for point in [back, provider] {
        click(&mut app, point);
        paint(&mut app);
        assert_eq!(
            app.settings_agent_subpage(),
            Some(SettingsAgentSubpage::RouteHub)
        );
        let ed = route(&mut app).editor.as_ref().unwrap();
        assert!(ed.model_settings.is_none());
        assert_eq!(ed.model_filter.text(), "reasoner");
        app.connect_open_model_settings(ID);
        paint(&mut app);
    }
    click(&mut app, ai);
    assert!(app.settings_agent_subpage().is_none());
    assert!(app.agent.modal.is_none() && app.settings.open);
    let _ = std::fs::remove_dir_all(dir);
}

/// 【模型请求】【桌面回归】验证两级编辑、隐藏请求头、取消、错误定位、窄屏滚动和保存重载。
#[test]
fn request_fields_save_independent_overrides_and_restore_inheritance() {
    use winc_agent::kernel::ai::RequestField;
    use winc_agent::provider_store::load_local_providers_snapshot;

    let (mut app, dir) = build_route_test_app("request-fields", false);
    let path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(path.clone());
    prepare_editor(&mut app);
    // 1. 【模型请求】【供应商】无效输入阻止写入，正确值随父页保留
    press(&mut app, ConnectHit::ToggleRequest(false));
    let ed = route(&mut app).editor.as_mut().unwrap();
    assert_eq!(ed.focused, Field::Request(RequestField::Headers));
    ed.request.inputs[0].set_text(r#"{"X-Id":"$TEST_TENANT"}"#);
    ed.request.inputs[1].set_text(r#"{"temperature":0.3,"top_p":0.8}"#);
    ed.request.inputs[2].set_text("0");
    ed.request.inputs[3].set_text("2");
    app.connect_save_editor(false);
    paint(&mut app);
    assert!(!path.exists());
    assert_eq!(
        route(&mut app).editor.as_ref().unwrap().focused,
        Field::Request(RequestField::Timeout)
    );
    app.connect_focused_field_mut().unwrap().set_text("45");
    app.on_agent_field_edited(crate::app::AgentFocus::Modal);
    press(&mut app, ConnectHit::RevealRequestHeaders(false));
    assert!(route(&mut app).editor.as_ref().unwrap().request.reveal);
    maybe_save_shot(&mut app, "request-provider");
    press(&mut app, ConnectHit::ToggleRequest(false));
    assert!(!route(&mut app).editor.as_ref().unwrap().request.reveal);

    // 2. 【模型请求】【模型配置】取消不改父页，保存后只影响当前模型
    app.connect_open_model_settings(ID);
    paint(&mut app);
    press(&mut app, ConnectHit::ToggleRequest(true));
    draft(&mut app).request.inputs[1].set_text("discard");
    press(&mut app, ConnectHit::CancelModelSettings);
    app.connect_open_model_settings(ID);
    paint(&mut app);
    press(&mut app, ConnectHit::ToggleRequest(true));
    assert!(
        draft(&mut app)
            .request
            .inputs
            .iter()
            .all(|input| input.text().is_empty())
    );
    app.frame.renderer = Some(offscreen(&app, (380.0, 508.0), SCALE));
    draft(&mut app).request.inputs[1].set_text("[]");
    app.connect_save_model_settings();
    paint(&mut app);
    assert_eq!(draft(&mut app).focused, Field::Request(RequestField::Body));
    assert_eq!(
        hit(
            &app,
            ConnectHit::EditorField(Field::Request(RequestField::Body))
        )
        .h,
        28.0
    );
    app.connect_focused_field_mut()
        .unwrap()
        .set_text(r#"{"temperature":0.9}"#);
    app.on_agent_field_edited(crate::app::AgentFocus::Modal);
    for id in [RequestField::Timeout, RequestField::Retries] {
        route(&mut app).editor.as_mut().unwrap().step_focus(false);
        paint(&mut app);
        assert_eq!(draft(&mut app).focused, Field::Request(id));
        assert_eq!(
            hit(&app, ConnectHit::EditorField(Field::Request(id))).h,
            28.0
        );
    }
    app.connect_focused_field_mut().unwrap().set_text("0");
    maybe_save_shot(&mut app, "request-model-narrow");
    press(&mut app, ConnectHit::SaveModelSettings);
    assert!(!path.exists());
    app.connect_save_editor(false);
    let snapshot = load_local_providers_snapshot(Some(&path));
    let record = &snapshot.providers[0];
    let requests = &record.requests;
    assert_eq!(requests.provider.headers["X-Id"], "$TEST_TENANT");
    assert_eq!(requests.model(ID).timeout_seconds, None);
    assert_eq!(requests.effective(ID).timeout_seconds, Some(45));
    assert_eq!(requests.effective(ID).max_retries, Some(0));
    assert_eq!(requests.effective(ID).extra_body["temperature"], 0.9);
    assert_eq!(requests.effective(ID).extra_body["top_p"], 0.8);
    assert_eq!(
        requests.effective(&record.models[1].id).max_retries,
        Some(2)
    );

    // 3. 【模型请求】【恢复继承】保留不在列表首位的默认模型，清空覆盖后继承供应商的值
    let other = &record.models[1].id;
    winc_agent::provider_store::set_default_route_to_local(&path, Some(&record.id), Some(other))
        .unwrap();
    route(&mut app).reload_snapshot();
    app.handle_agent_connect_hit(ConnectHit::EditProvider(0), 0.0, 0.0);
    app.connect_open_model_settings(ID);
    let settings = draft(&mut app);
    assert_eq!(settings.request.inputs[3].text(), "0");
    assert!(settings.request.inputs[2].text().is_empty());
    for field in &mut settings.request.inputs {
        field.set_text("");
    }
    app.connect_save_model_settings();
    app.connect_save_editor(false);
    let snapshot = load_local_providers_snapshot(Some(&path));
    assert_eq!(snapshot.default_model.as_ref(), Some(other));
    assert_eq!(
        snapshot.providers[0].requests.effective(ID).max_retries,
        Some(2)
    );
    let _ = std::fs::remove_dir_all(dir);
}
