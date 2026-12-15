//! 【Winc Agent】【内置内核模型配置 UI 上下文上限快捷调节回归与视觉快照测试】覆盖：
//! 1. 模型浮层展示内置内核 `200k / 300k / 400k / 500k / 最大` 快捷预设与「自定义」入口；
//! 2. 点击预设即时更新 `context_window` 与生效状态摘要；
//! 3. 展开自定义输入框校验非法值拦截、合法值（`256k`）生效与点击「最大」恢复原始容量；
//! 4. 外部 ACP 后端无 `context_limit` 配置项时自动隐藏该区域；
//! 5. 亮/暗双主题离屏快照核验。

use std::path::PathBuf;

use winc_agent::acp::{ConfigChoice, ConfigOption};

use super::*;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};

/// 构造包含内置内核完整 `model` / `thought_level` / `context_limit` 配置项的测试数据集。
fn builtin_model_context_options() -> Vec<ConfigOption> {
    vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "relay/gemini-3-pro".into(),
            options: vec![
                ConfigChoice {
                    value: "relay/gemini-3-pro".into(),
                    name: "Gemini 3 Pro".into(),
                    description: "relay [openai] · 1m ctx · 思考 · 可用".into(),
                },
                ConfigChoice {
                    value: "deepseek/deepseek-v4.1".into(),
                    name: "DeepSeek-V4.1".into(),
                    description: "deepseek [openai] · 128k ctx · 思考 · 可用".into(),
                },
                ConfigChoice {
                    value: "anthropic/claude-4.5-sonnet".into(),
                    name: "Claude 4.5 Sonnet".into(),
                    description: "anthropic [anthropic] · 200k ctx · 思考 · 可用".into(),
                },
            ],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Thinking".into(),
            category: "thought_level".into(),
            current_value: "high".into(),
            options: vec![
                ConfigChoice {
                    value: "off".into(),
                    name: "Off".into(),
                    description: "关闭显式推理思考".into(),
                },
                ConfigChoice {
                    value: "medium".into(),
                    name: "Medium".into(),
                    description: "推理深度 medium".into(),
                },
                ConfigChoice {
                    value: "high".into(),
                    name: "High".into(),
                    description: "推理深度 high".into(),
                },
                ConfigChoice {
                    value: "max".into(),
                    name: "Max".into(),
                    description: "推理深度 max".into(),
                },
            ],
        },
        ConfigOption {
            id: "context_limit".into(),
            name: "Context".into(),
            category: "context_limit".into(),
            current_value: "max".into(),
            options: vec![
                ConfigChoice {
                    value: "200000".into(),
                    name: "200k".into(),
                    description: "生效上下文 200k · 模型容量 1m".into(),
                },
                ConfigChoice {
                    value: "300000".into(),
                    name: "300k".into(),
                    description: "生效上下文 300k · 模型容量 1m · 甜点推荐".into(),
                },
                ConfigChoice {
                    value: "400000".into(),
                    name: "400k".into(),
                    description: "生效上下文 400k · 模型容量 1m · 甜点推荐".into(),
                },
                ConfigChoice {
                    value: "500000".into(),
                    name: "500k".into(),
                    description: "生效上下文 500k · 模型容量 1m".into(),
                },
                ConfigChoice {
                    value: "max".into(),
                    name: "最大 (1m)".into(),
                    description: "使用模型原始最大容量 1m，不设覆盖上限".into(),
                },
            ],
        },
    ]
}

fn build_v10_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v10-model-ctx".into());
    app.agent.transcript.title = Some("模型上下文快捷调节".into());
    app.agent.config_options = builtin_model_context_options();
    app.agent.transcript.context_window = 1_000_000;
    app.agent.transcript.context_used = 120_000;
    app.relayout();
    (app, dir)
}

fn shoot_v10(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn model_hub_adjusts_builtin_context_limit_presets_and_custom_input_in_light_and_dark() {
    let (mut app, dir) = build_v10_app("agent-v10-model-ctx-light", false);
    app.open_agent_picker(AgentPickerKind::Model);
    paint(&mut app);

    // 1. 【Winc Agent】【模型选择】底栏默认只展示容量，点击后展开预设与自定义入口
    assert!(app.hits.agent.hit_rect(AgentHit::PickerContextOption(0)).is_none());
    let capacity = app.hits.agent.hit_rect(AgentHit::PickerContextToggle).unwrap();
    click(&mut app, (capacity.x + 5.0, capacity.y + 5.0));
    paint(&mut app);
    for i in 0..5 {
        assert!(
            app.hits.agent.hit_rect(AgentHit::PickerContextOption(i)).is_some(),
            "内置内核模型浮层应渲染第 {i} 个上下文预设按钮"
        );
    }
    let custom_toggle = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextCustomToggle)
        .expect("模型浮层应包含「自定义」上下文开关");

    // 2. 点击 300k 甜点预设（索引 1），立即生效并更新显示容量与状态摘要
    let p300 = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextOption(1))
        .unwrap();
    click(&mut app, (p300.x + p300.w / 2.0, p300.y + p300.h / 2.0));
    paint(&mut app);
    assert_eq!(app.agent.transcript.context_window, 300_000);
    let view = app.agent_model_context_limit_view().unwrap();
    assert_eq!(view.summary_label, "生效 300k / 1m");
    assert!(view.is_overridden);
    shoot_v10(&mut app, "agent-v10-model-context-light");

    // 3. 展开自定义输入框，先校验非法输入拦截，再提交 256k 生效
    click(
        &mut app,
        (
            custom_toggle.x + custom_toggle.w / 2.0,
            custom_toggle.y + custom_toggle.h / 2.0,
        ),
    );
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerContextInput).is_some(),
        "点击自定义后应展开内联输入框"
    );
    if let Some(AgentModal::Picker(pk)) = &mut app.agent.modal {
        pk.context_input.set_text("invalid-ctx");
    }
    let apply_r = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextApply)
        .expect("自定义输入行应包含「应用」按钮");
    click(
        &mut app,
        (apply_r.x + apply_r.w / 2.0, apply_r.y + apply_r.h / 2.0),
    );
    if let Some(AgentModal::Picker(pk)) = &app.agent.modal {
        assert!(pk.context_error.is_some(), "非法上下文值应给出行内错误提示");
    }

    if let Some(AgentModal::Picker(pk)) = &mut app.agent.modal {
        pk.context_input.set_text("256k");
    }
    paint(&mut app);
    let apply_r2 = app.hits.agent.hit_rect(AgentHit::PickerContextApply).unwrap();
    click(
        &mut app,
        (apply_r2.x + apply_r2.w / 2.0, apply_r2.y + apply_r2.h / 2.0),
    );
    paint(&mut app);
    assert_eq!(app.agent.transcript.context_window, 256_000);
    let view2 = app.agent_model_context_limit_view().unwrap();
    assert_eq!(view2.active_custom_label.as_deref(), Some("256k"));
    assert_eq!(view2.summary_label, "生效 256k / 1m");

    // 4. 点击「最大」恢复模型原始最大容量 1m
    let max_idx = view2
        .presets
        .iter()
        .find(|p| p.short_label == "最大")
        .unwrap()
        .option_idx;
    let max_r = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextOption(max_idx))
        .unwrap();
    click(&mut app, (max_r.x + max_r.w / 2.0, max_r.y + max_r.h / 2.0));
    paint(&mut app);
    assert_eq!(app.agent.transcript.context_window, 1_000_000);
    assert!(!app.agent_model_context_limit_view().unwrap().is_overridden);

    // 5. 暗色主题下采集展开自定义输入框的视觉快照
    let (mut dark_app, dark_dir) = build_v10_app("agent-v10-model-ctx-dark", true);
    dark_app.open_agent_picker(AgentPickerKind::Model);
    paint(&mut dark_app);
    let capacity = dark_app.hits.agent.hit_rect(AgentHit::PickerContextToggle).unwrap();
    click(&mut dark_app, (capacity.x + 5.0, capacity.y + 5.0));
    paint(&mut dark_app);
    let dp = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextOption(2))
        .unwrap();
    click(&mut dark_app, (dp.x + dp.w / 2.0, dp.y + dp.h / 2.0));
    paint(&mut dark_app);
    let dct = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::PickerContextCustomToggle)
        .unwrap();
    click(&mut dark_app, (dct.x + dct.w / 2.0, dct.y + dct.h / 2.0));
    if let Some(AgentModal::Picker(pk)) = &mut dark_app.agent.modal {
        pk.context_input.set_text("350k");
    }
    shoot_v10(&mut dark_app, "agent-v10-model-context-custom-dark");

    // 6. 非内置后端（无 context_limit 选项）不展示上下文上限调节区
    app.agent
        .config_options
        .retain(|c| c.id != "context_limit" && c.category != "context_limit");
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerContextOption(0)).is_none()
            && app
                .hits
                .agent
                .hit_rect(AgentHit::PickerContextCustomToggle)
                .is_none(),
        "未暴露 context_limit 的外部后端不应展示上下文上限调节区"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}
