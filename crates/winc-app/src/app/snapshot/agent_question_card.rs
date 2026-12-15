//! 【Winc Agent】【问答卡回归】覆盖选择、核对、滚动与提交记录。

use super::*;
use crate::app::agent::AgentHit;
use winc_agent::acp::{
    ElicitationField, ElicitationFieldKind as Kind, ElicitationOption, ElicitationRequest,
};
use winc_agent::transcript::QuestionAnswer;

/// 【Winc Agent】【题目样例】按 title 和 kind 构建必填题，键名沿用题干。
fn field(title: &str, kind: Kind) -> ElicitationField {
    ElicitationField {
        key: title.into(),
        title: title.into(),
        description: String::new(),
        required: true,
        kind,
        other_key: Some(format!("{title}_other")),
        other_title: "其他".into(),
    }
}

/// 【Winc Agent】【选项样例】将 labels 中的名称和说明配对，保留原顺序。
fn options(labels: &[(&str, &str)]) -> Vec<ElicitationOption> {
    labels
        .iter()
        .map(|(label, desc)| ElicitationOption {
            label: (*label).into(),
            value: (*label).into(),
            description: (*desc).into(),
        })
        .collect()
}

/// 【Winc Agent】【问答场景】用 name 隔离样例目录，按 narrow 选择浅色窄栏或深色宽栏，打开 fields 表单。
fn questions(name: &str, narrow: bool, fields: Vec<ElicitationField>) -> App {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, !narrow);
    if narrow {
        app.open_path(&dir.join("short.rs"));
    }
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = !narrow;
    app.agent.width = 340.0;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("questions".into());
    app.focus = Focus::Agent(AgentFocus::Composer);
    app.relayout();
    app.open_agent_elicitation(ElicitationRequest {
        rpc_id: serde_json::json!(1),
        session_id: "questions".into(),
        elicitation_id: name.into(),
        mode: "form".into(),
        message: String::new(),
        url: None,
        fields,
    });
    paint(&mut app);
    app
}

/// 【Winc Agent】【点击控件】验证 app 中 hit 的实际命中位置并重绘。
fn press(app: &mut App, hit: AgentHit) {
    let r = app
        .hits
        .agent
        .hit_rect(hit)
        .unwrap_or_else(|| panic!("未显示 {hit:?}"));
    let point = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    assert_eq!(app.hits.agent.hit_at(point.0, point.1), Some(hit));
    click(app, point);
    paint(app);
}

/// 【Winc Agent】【多题作答】单选进入下一题，多选和自填按原序一起核对，修改后再提交。
#[test]
fn guided_answers_match_saved_record() {
    let first = field(
        "如何安排这次更新？",
        Kind::SingleSelect(options(&[
            ("分阶段发布", "先向部分用户开放，确认稳定后再扩大范围"),
            ("一次发布", "所有用户同时收到更新"),
        ])),
    );
    let second = field(
        "需要通知哪些人？",
        Kind::MultiSelect {
            options: options(&[("开发团队", ""), ("测试团队", ""), ("产品团队", "")]),
            min_items: None,
            max_items: None,
        },
    );
    let mut app = questions("question-guided", true, vec![first, second]);
    shoot_if_asked(&mut app, "question-first");
    assert!(app.hits.agent.hit_rect(AgentHit::QuestionSkip).is_none());
    press(&mut app, AgentHit::ElicitationOption(0));
    assert_eq!(app.agent.elicitation.as_ref().unwrap().field_index, 1);
    press(&mut app, AgentHit::ElicitationOption(2));
    press(&mut app, AgentHit::ElicitationOption(0));
    press(&mut app, AgentHit::ElicitationCustomInput);
    let el = app.agent.elicitation.as_mut().unwrap();
    assert!(el.editing_custom);
    el.custom_inputs[1].set_text("运营团队");
    shoot_if_asked(&mut app, "question-many");
    press(&mut app, AgentHit::ElicitationSubmit);
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(el.summary);
    assert_eq!(el.answer_text(1), "开发团队、产品团队、运营团队");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ElicitationCustomInput)
            .is_none()
    );
    shoot_if_asked(&mut app, "question-summary");
    press(&mut app, AgentHit::QuestionStep(0));
    press(&mut app, AgentHit::ElicitationCustomInput);
    let el = app.agent.elicitation.as_mut().unwrap();
    assert!(el.selections[0].is_empty());
    el.custom_inputs[0].set_text("暂缓发布");
    press(&mut app, AgentHit::QuestionStep(2));
    press(&mut app, AgentHit::ElicitationSubmit);
    assert!(app.agent.elicitation.is_none());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Composer));
    let transcript = &app.agent.transcript;
    let record = transcript
        .question_record(transcript.entries.last().unwrap().id)
        .unwrap();
    assert_eq!(record.items.len(), 2);
    for (item, expected) in record
        .items
        .iter()
        .zip(["暂缓发布", "开发团队、产品团队、运营团队"])
    {
        let QuestionAnswer::Selected(values) = &item.answer else {
            panic!("答案类型错误")
        };
        assert_eq!(values.join("、"), expected);
    }
    shoot_if_asked(&mut app, "question-record");
}

/// 【Winc Agent】【长列表】滚轮能到达末项，同时保持自填和提交位置；单题必须显式提交。
#[test]
fn long_list_scrolls_independently() {
    let list = (1..=12)
        .map(|i| ElicitationOption {
            value: i.to_string(),
            label: format!("发布通道 {i}"),
            description: "使用独立的更新策略和通知范围".into(),
        })
        .collect();
    let mut app = questions(
        "question-long",
        false,
        vec![field("选择更新通道", Kind::SingleSelect(list))],
    );
    let last = AgentHit::ElicitationOption(11);
    assert!(app.hits.agent.hit_rect(last).is_none());
    let input = app
        .hits
        .agent
        .hit_rect(AgentHit::ElicitationCustomInput)
        .unwrap();
    let (area, max) = app.hits.agent.question_scroll.unwrap();
    assert!(max > 0.0);
    assert!(app.agent_wheel((area.x + 30.0, area.y + 50.0), 0.0, -max, false));
    paint(&mut app);
    assert_eq!(
        app.hits
            .agent
            .hit_rect(AgentHit::ElicitationCustomInput)
            .unwrap()
            .y,
        input.y
    );
    press(&mut app, last);
    assert_eq!(
        app.agent.elicitation.as_ref().unwrap().answer_text(0),
        "发布通道 12"
    );
    shoot_if_asked(&mut app, "question-scroll");
    press(&mut app, AgentHit::ElicitationCancel);
    assert!(app.agent.elicitation.is_none());
}

/// 【Winc Agent】【核对校验】可选题允许清空，核对提交时自动定位到未完成的必填题。
#[test]
fn summary_validates_required_fields() {
    let mut optional = field(
        "备注",
        Kind::Text {
            default: "旧备注".into(),
        },
    );
    optional.required = false;
    let mut app = questions(
        "question-validation",
        false,
        vec![
            optional,
            field(
                "请填写发布日期",
                Kind::Text {
                    default: String::new(),
                },
            ),
        ],
    );
    press(&mut app, AgentHit::QuestionSkip);
    let el = app.agent.elicitation.as_ref().unwrap();
    assert_eq!(el.field_index, 1);
    assert!(el.answer_text(0).is_empty());
    assert!(el.editing_custom);
    shoot_if_asked(&mut app, "question-text");
    press(&mut app, AgentHit::QuestionStep(2));
    press(&mut app, AgentHit::ElicitationSubmit);
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(!el.summary && el.editing_custom);
    assert_eq!(el.field_index, 1);
}

/// 【Winc Agent】【问答键盘】验证数字、方向键、空格、切题与核对提交，输入框保留数字键。
#[test]
fn keyboard_navigation_requires_explicit_confirmation() {
    use winit::keyboard::{Key, NamedKey::*};
    let first = field(
        "选择方式",
        Kind::SingleSelect(options(&[("线上", ""), ("线下", "")])),
    );
    let second = field(
        "选择日期",
        Kind::MultiSelect {
            options: options(&[("周一", ""), ("周二", "")]),
            min_items: None,
            max_items: None,
        },
    );
    let mut app = questions("question-keyboard", false, vec![first, second]);
    let digit = Key::Character("2".into());
    assert!(app.question_shortcut(&digit, "2", false, false, false));
    assert_eq!(
        app.agent.elicitation.as_ref().unwrap().answer_text(0),
        "线下"
    );
    for key in [ArrowDown, Space, Enter] {
        assert!(app.question_shortcut(&Key::Named(key), "", false, false, false));
    }
    assert!(app.question_shortcut(&Key::Named(Enter), "", false, false, true));
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(el.summary);
    assert_eq!(el.answer_text(1), "周二");
    assert!(app.question_shortcut(&digit, "2", false, false, false));
    assert!(!app.agent.elicitation.as_ref().unwrap().summary);
    app.focus_question_input();
    assert!(!app.question_shortcut(&digit, "2", false, false, false));
    assert!(app.question_shortcut(&Key::Named(Tab), "", false, false, false));
    assert!(app.agent.elicitation.as_ref().unwrap().summary);
    assert!(app.question_shortcut(&Key::Named(Enter), "", false, false, false));
    assert!(app.agent.elicitation.is_none());
}
