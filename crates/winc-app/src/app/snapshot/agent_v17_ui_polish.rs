//! 【Winc Agent】【动态模型图标与自适应按钮排版端到端回归测试】覆盖：
//! 1. 输入台当前模型按钮、模型选择浮层与供应商预设网格复用 `models.dev` 着色 SVG 图标；
//! 2. 思考流光行无前置星标且亮/暗双主题绘制正常；
//! 3. 权限审批抽屉长文案按钮宽栏按内容加权分配、窄栏自动纵向堆叠，不发生左右硬裁切。

use std::path::PathBuf;

use super::*;
use crate::app::agent::AgentHit;

/// 构造离屏最大化 Agent 测试实例。
fn build_v17_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v17-ui".into());
    app.agent.transcript.title = Some("图标与按钮排版校验".into());
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v17(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn composer_model_logo_renders_models_dev_svg_and_activity_row_renders_cleanly() {
    use winc_agent::acp::{ConfigChoice, ConfigOption};

    let (mut app, dir) = build_v17_app("agent-v17-model-logo", false);
    app.agent.config_options = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: "workbuddy/deepseek-v4.1-flash".into(),
        options: vec![ConfigChoice {
            value: "workbuddy/deepseek-v4.1-flash".into(),
            name: "DeepSeek V4.1 Flash 1017".into(),
            description: String::new(),
        }],
    }];
    app.agent.transcript.push_user("检查模型图标与思考动效".into(), Vec::new());

    // 1. 确认原始模型 ID 与展示名分别准确提取
    assert_eq!(app.current_agent_model_raw_id(), "workbuddy/deepseek-v4.1-flash");
    assert_eq!(app.current_agent_model_label(), "DeepSeek V4.1 Flash 1017");

    // 2. 空闲态先对比未注入 SVG（星标回退）与注入 SVG（模型图标）两帧像素，排除动效干扰
    app.agent.busy = false;
    paint(&mut app);
    let fallback_pixels = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap()
        .pixels
        .clone();

    // 3. 注入 models.dev 真实 DeepSeek currentColor SVG 后，模型按钮前置图标切换为光栅化 SVG
    let sample_svg = r#"<svg width="24" height="24" viewBox="0 0 40 40" xmlns="http://www.w3.org/2000/svg"><path d="M35.6638 9.91965C35.3251 9.75432 35.1785 10.0703 34.9811 10.2316C34.9131 10.2836 34.8558 10.3516 34.7985 10.413C34.3025 10.9423 33.7238 11.289 32.9678 11.2476C31.8625 11.1863 30.9186 11.533 30.0839 12.3783C29.9066 11.3356 29.3173 10.7143 28.4213 10.3143C27.9519 10.1063 27.4773 9.89965 27.148 9.44766C26.9186 9.12633 26.856 8.76767 26.7413 8.41568C26.668 8.20235 26.5946 7.98502 26.3506 7.94902C26.084 7.90769 25.98 8.13035 25.876 8.31702C25.4587 9.07967 25.2973 9.91965 25.3133 10.7703C25.3493 12.6849 26.1573 14.2102 27.764 15.2942C27.9466 15.4182 27.9933 15.5435 27.9359 15.7249C27.8266 16.0982 27.696 16.4609 27.5813 16.8355C27.508 17.0742 27.3986 17.1248 27.1426 17.0222C26.2777 16.6504 25.4919 16.1164 24.828 15.4489C23.6854 14.3449 22.6534 13.1263 21.3654 12.1716C21.067 11.9511 20.7606 11.7416 20.4468 11.5436C19.1335 10.2676 20.6201 9.21967 20.9641 9.09567C21.3241 8.965 21.0881 8.51968 19.9254 8.52501C18.7628 8.53035 17.6988 8.91834 16.3428 9.43699C16.1413 9.51421 15.934 9.57529 15.7229 9.61966C14.4557 9.38091 13.1598 9.33506 11.8789 9.48366C9.36565 9.76365 7.35902 10.953 5.88305 12.9809C4.10975 15.4182 3.69243 18.1888 4.20308 21.0768C4.74041 24.122 6.29504 26.6433 8.683 28.6139C11.1603 30.6579 14.0122 31.6592 17.2668 31.4672C19.2428 31.3539 21.4441 31.0886 23.9254 28.9873C24.552 29.2993 25.208 29.4233 26.2986 29.5166C27.1386 29.5953 27.9466 29.4766 28.5719 29.3459C29.5519 29.1379 29.4839 28.23 29.1306 28.0646C26.2573 26.726 26.888 27.2713 26.3133 26.83C27.7746 25.102 29.9746 23.3074 30.8359 17.4928C30.9026 17.0302 30.8452 16.7395 30.8359 16.3662C30.8306 16.1395 30.8826 16.0502 31.1426 16.0249C31.8639 15.95 32.5637 15.7349 33.2025 15.3915C35.0638 14.3742 35.8158 12.7049 35.9931 10.7023C36.0198 10.3956 35.9878 10.081 35.6638 9.91965ZM19.4414 27.9433C16.6562 25.754 15.3055 25.0327 14.7482 25.0634C14.2256 25.0954 14.3202 25.6913 14.4349 26.0807C14.5549 26.4647 14.7109 26.7286 14.9295 27.066C15.0815 27.2886 15.1855 27.6206 14.7789 27.87C13.8816 28.4246 12.3229 27.6833 12.2496 27.6473C10.435 26.578 8.91632 25.1673 7.84834 23.2381C6.81637 21.3808 6.21638 19.3888 6.11771 17.2622C6.09105 16.7475 6.24171 16.5662 6.7537 16.4729C7.42583 16.3442 8.11451 16.3267 8.79233 16.4209C11.6349 16.8368 14.0536 18.1075 16.0828 20.1194C17.2402 21.2661 18.1161 22.6354 19.0188 23.974C19.9788 25.3953 21.0108 26.75 22.3254 27.8593C22.7894 28.2486 23.1587 28.5446 23.5134 28.7619C22.4441 28.8819 20.6601 28.9086 19.4414 27.9433Z" fill="currentColor"/></svg>"#;
    app.agent.model_logos.inject_svg_for_test(
        "workbuddy/deepseek-v4.1-flash",
        "DeepSeek V4.1 Flash 1017",
        "builtin",
        "deepseek",
        sample_svg,
    );
    shoot_v17(&mut app, "agent-v17-model-logo-light");
    let svg_pixels = app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap()
        .pixels
        .clone();
    assert_ne!(
        fallback_pixels, svg_pixels,
        "注入 models.dev SVG 图标后，输入台模型按钮渲染像素应替换默认星标"
    );

    // 4. 打开模型选择浮层验证列表项同步复用共享 DeepSeek SVG 图标
    app.open_agent_picker(crate::app::agent::AgentPickerKind::Model);
    shoot_v17(&mut app, "agent-v17-model-picker-logo-light");
    app.agent.modal = None;

    // 5. 打开本地供应商预设网格验证 DeepSeek 瓷砖复用共享 SVG 图标替换双字母徽标
    let mut fresh_app = app_with(&dir, false);
    fresh_app.agent.open = true;
    fresh_app.agent.activated = true;
    fresh_app.agent.maximized = true;
    fresh_app.agent.motion = None;
    fresh_app.agent.grow = None;
    fresh_app.open_agent_connect_modal_with_path(dir.join("empty-models-logos.json"));
    paint(&mut fresh_app);
    let provider_fallback_px = fresh_app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap()
        .pixels
        .clone();
    fresh_app.agent.model_logos.inject_provider_svg_for_test(
        "deepseek",
        "https://api.deepseek.com/v1",
        "deepseek",
        sample_svg,
    );
    shoot_v17(&mut fresh_app, "agent-v17-connect-logos-light");
    let provider_svg_px = fresh_app
        .frame
        .renderer
        .as_ref()
        .unwrap()
        .snapshot()
        .unwrap()
        .pixels
        .clone();
    assert_ne!(
        provider_fallback_px, provider_svg_px,
        "注入供应商 SVG 图标后，供应商预设网格徽标像素应替换双字母回退"
    );

    // 6. 开启思考流光态与暗色主题下重新着色光栅化并验证无崩溃
    app.agent.busy = true;
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
    app.relayout();
    shoot_v17(&mut app, "agent-v17-model-logo-dark");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 【Winc Agent】【审批分页】验证窄栏下可查看全部外部路径，翻页不会提交审批或移动决策按钮。
#[test]
fn permission_drawer_pages_keep_decision_buttons_in_place() {
    use winc_agent::acp::{PermissionOption, PermissionRequest};

    // 1. 在窄停靠栏模拟包含多个外部文件的审批请求
    let (mut app, dir) = build_v17_app("agent-permission-pages", false);
    app.open_path(&dir.join("short.rs"));
    app.agent.maximized = false;
    app.agent.width = 340.0;
    app.relayout();
    let paths = (0..9)
        .map(|i| format!("/project/sibling/crates/example/src/file_{i}.rs"))
        .collect::<Vec<_>>()
        .join(", ");
    let req = PermissionRequest {
        rpc_id: serde_json::json!(8),
        session_id: "sess-v17-ui".into(),
        tool_call_id: "patch".into(),
        title: format!("工作区外写入 · apply_patch · {paths}"),
        kind: "edit".into(),
        raw_input: None,
        audit_escalation: None,
        options: [("allow_once", "本次允许"), ("reject_once", "拒绝")]
            .into_iter()
            .map(|(id, name)| PermissionOption {
                option_id: id.into(),
                name: name.into(),
                kind: id.into(),
            })
            .collect(),
    };
    app.agent.permission = Some(crate::app::agent::PermissionModalState::new(req));
    shoot_v17(&mut app, "agent-permission-pages-first");
    let allow = app.hits.agent.hit_rect(AgentHit::PermissionOption(0)).unwrap();
    let reject = app.hits.agent.hit_rect(AgentHit::PermissionOption(1)).unwrap();

    // 2. 逐页查看至末页，确认两个决策按钮均未移动
    let mut page = 0;
    while let Some(btn) = app.hits.agent.hit_rect(AgentHit::PermissionPage(page + 1)) {
        assert!(btn.bottom() < allow.y);
        page += 1;
        assert!(page < 30);
        app.handle_agent_hit_click(AgentHit::PermissionPage(page), btn.x, btn.y);
        paint(&mut app);
        let perm = app.agent.permission.as_ref().unwrap();
        assert_eq!(perm.detail_page, page);
        assert_eq!(perm.selected_idx, 0);
        for (idx, original) in [allow, reject].into_iter().enumerate() {
            let current = app.hits.agent.hit_rect(AgentHit::PermissionOption(idx)).unwrap();
            assert_eq!((current.x, current.y), (original.x, original.y));
        }
    }
    assert!(page > 1);
    shoot_v17(&mut app, "agent-permission-pages-last");
    let prev = AgentHit::PermissionPage(page - 1);
    let btn = app.hits.agent.hit_rect(prev).unwrap();
    app.handle_agent_hit_click(prev, btn.x, btn.y);
    assert_eq!(app.agent.permission.as_ref().unwrap().detail_page, page - 1);

    // 3. 新审批从首页开始，短标题不显示翻页按钮
    let mut req = app.agent.permission.take().unwrap().req;
    req.title = "edit: local.rs".into();
    app.agent.permission = Some(crate::app::agent::PermissionModalState::new(req));
    paint(&mut app);
    assert_eq!(app.agent.permission.as_ref().unwrap().detail_page, 0);
    assert!(app.hits.agent.hit_rect(AgentHit::PermissionPage(1)).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn permission_drawer_buttons_adapt_to_long_labels_inline_and_stacked_without_clipping() {
    use winc_agent::acp::{PermissionOption, PermissionRequest};

    let (mut app, dir) = build_v17_app("agent-v17-perm-buttons", false);
    app.agent.permission = Some(crate::app::agent::modals::PermissionModalState::new(
        PermissionRequest {
            rpc_id: serde_json::json!(1),
            session_id: "sess-v17-ui".into(),
            tool_call_id: "call-exec-1".into(),
            title: "bash: Get-Location; git rev-parse --show-toplevel 2>$null; git branch --show-current".into(),
            kind: "execute".into(),
            raw_input: None,
            audit_escalation: None,
            options: vec![
                PermissionOption {
                    option_id: "allow_once".into(),
                    name: "本次允许".into(),
                    kind: "allow_once".into(),
                },
                PermissionOption {
                    option_id: "allow_always".into(),
                    name: "本会话始终允许 execute 类操作".into(),
                    kind: "allow_always".into(),
                },
                PermissionOption {
                    option_id: "reject_once".into(),
                    name: "拒绝".into(),
                    kind: "reject_once".into(),
                },
            ],
        },
    ));

    // 1. 宽栏下单行排布：长文案按钮按内容分配更宽空间，三按钮同高且无重叠
    shoot_v17(&mut app, "agent-v17-perm-wide-light");
    let b0 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(0))
        .expect("按钮 0 热区应存在");
    let b1 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(1))
        .expect("按钮 1 热区应存在");
    let b2 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(2))
        .expect("按钮 2 热区应存在");
    assert!(
        (b0.y - b1.y).abs() < 1.0 && (b1.y - b2.y).abs() < 1.0,
        "宽栏应排布在同一行"
    );
    assert!(
        b1.w > b0.w + 40.0 && b1.w > b2.w + 40.0,
        "中间长文案按钮应按真实宽度获得更大空间，实际宽: b0={}, b1={}, b2={}",
        b0.w,
        b1.w,
        b2.w
    );
    assert!(b0.right() < b1.x && b1.right() < b2.x, "同行按钮不得重叠");

    // 2. 打开文件进入并排窄停靠栏（无法单行容纳全部完整文案），验证自动切换为全宽纵向堆叠不裁切
    app.open_path(&dir.join("short.rs"));
    app.agent.maximized = false;
    app.agent.width = 340.0;
    app.relayout();
    shoot_v17(&mut app, "agent-v17-perm-narrow-light");
    let nb0 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(0))
        .expect("窄栏按钮 0 热区应存在");
    let nb1 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(1))
        .expect("窄栏按钮 1 热区应存在");
    let nb2 = app
        .hits
        .agent
        .hit_rect(AgentHit::PermissionOption(2))
        .expect("窄栏按钮 2 热区应存在");
    assert!(
        nb0.bottom() <= nb1.y && nb1.bottom() <= nb2.y,
        "窄栏应自动纵向堆叠且不重叠: nb0={nb0:?}, nb1={nb1:?}, nb2={nb2:?}"
    );
    assert!(
        nb1.w >= 260.0,
        "纵向堆叠后按钮应占满抽屉内宽，实际为 {}",
        nb1.w
    );

    let _ = std::fs::remove_dir_all(&dir);
}
