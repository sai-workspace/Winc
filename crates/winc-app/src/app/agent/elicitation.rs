//! 【Winc Agent】【交互式提问抽屉状态与键鼠逻辑】负责 `ask_user` / ACP `elicitation/create`
//! 多题表单的状态维护、自由输入自动聚焦、键盘导航（Enter/Tab/Esc/方向键/数字快捷选）、
//! 必填与数值校验、兼容 `other_key` 的标准载荷组装以及取消/同步收尾。

use std::collections::HashSet;

use serde_json::{Map, Value};
use winc_agent::acp::{
    AcpCommand, ElicitationField, ElicitationFieldKind, ElicitationRequest,
};
use winc_agent::transcript::{
    QuestionAnswer, QuestionRecord, QuestionRecordItem, is_generic_elicitation_message,
};
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `ask_user` 提问抽屉状态。
pub(crate) struct ElicitationModalState {
    pub(crate) req: ElicitationRequest,
    pub(super) review: Option<super::worker_permission::ReviewTarget>,
    pub(crate) field_index: usize,
    /// 各题选中的预设选项索引集合。
    pub(crate) selections: Vec<HashSet<usize>>,
    /// 各题聚焦高亮的选项位置（含末尾自定义输入槽）。
    pub(crate) cursors: Vec<usize>,
    /// 各题用户自填自由输入。
    pub(crate) custom_inputs: Vec<TextField>,
    pub(crate) editing_custom: bool,
}

impl ElicitationModalState {
    /// 基于服务端下发的 [`ElicitationRequest`] 构造表单状态；自由文本/数字或无预设选项题自动激活输入态。
    ///
    /// 参数:
    /// - `req`: 提问表单请求
    ///
    /// 返回:
    /// - 初始化完成的 [`ElicitationModalState`]
    pub(crate) fn new(req: ElicitationRequest) -> Self {
        let count = req.fields.len().max(1);
        let selections = vec![HashSet::new(); count];
        let cursors = vec![0; count];
        let mut custom_inputs = Vec::with_capacity(count);
        for f in &req.fields {
            let mut tf = TextField::default();
            match &f.kind {
                ElicitationFieldKind::Text { default }
                | ElicitationFieldKind::Number { default, .. }
                    if !default.is_empty() =>
                {
                    tf.set_text(default);
                }
                _ => {}
            }
            custom_inputs.push(tf);
        }
        if custom_inputs.is_empty() {
            custom_inputs.push(TextField::default());
        }
        let editing_custom = Self::field_prefers_text_input(req.fields.first());
        Self {
            req,
            review: None,
            field_index: 0,
            selections,
            cursors,
            custom_inputs,
            editing_custom,
        }
    }

    /// 判断目标题目是否默认直接进入文本输入态（纯文本、数字或无预设选项）。
    pub(crate) fn field_prefers_text_input(field: Option<&ElicitationField>) -> bool {
        match field.map(|f| &f.kind) {
            None
            | Some(ElicitationFieldKind::Text { .. } | ElicitationFieldKind::Number { .. }) => true,
            Some(ElicitationFieldKind::SingleSelect(opts)) => opts.is_empty(),
            Some(ElicitationFieldKind::MultiSelect { options, .. }) => options.is_empty(),
            Some(ElicitationFieldKind::Boolean { .. }) => false,
        }
    }

    /// 返回当前正在作答的题目定义。
    pub(crate) fn current_field(&self) -> Option<&ElicitationField> {
        self.req.fields.get(self.field_index)
    }

    /// 返回指定题目预设选项之后的“自定义输入”槽位序号。
    pub(crate) fn custom_option_index(&self, field_idx: usize) -> usize {
        self.req
            .fields
            .get(field_idx)
            .map_or(0, |f| match &f.kind {
                ElicitationFieldKind::SingleSelect(opts)
                | ElicitationFieldKind::MultiSelect { options: opts, .. } => opts.len(),
                ElicitationFieldKind::Boolean { .. } => 2,
                _ => 0,
            })
    }

    /// 判断指定题目是否已有有效选择或输入。
    pub(crate) fn is_field_answered(&self, field_idx: usize) -> bool {
        let Some(field) = self.req.fields.get(field_idx) else {
            return false;
        };
        let sel = self.selections.get(field_idx);
        let custom = self
            .custom_inputs
            .get(field_idx)
            .map(|t| t.text().trim())
            .unwrap_or("");
        match &field.kind {
            ElicitationFieldKind::SingleSelect(_) | ElicitationFieldKind::MultiSelect { .. } => {
                sel.is_some_and(|s| !s.is_empty()) || !custom.is_empty()
            }
            ElicitationFieldKind::Text { .. } | ElicitationFieldKind::Number { .. } => {
                !custom.is_empty()
            }
            ElicitationFieldKind::Boolean { .. } => true,
        }
    }

    /// 校验全部必填项与数值格式；若存在未满足项则返回 `(出错题号, 提示文案)`。
    fn validate(&self) -> Result<(), (usize, String)> {
        for (idx, field) in self.req.fields.iter().enumerate() {
            let sel = &self.selections[idx];
            let custom = self.custom_inputs[idx].text().trim();
            match &field.kind {
                ElicitationFieldKind::SingleSelect(_) => {
                    if field.required && sel.is_empty() && custom.is_empty() {
                        return Err((idx, format!("第 {} 题尚未选择或填写答案", idx + 1)));
                    }
                }
                ElicitationFieldKind::MultiSelect {
                    min_items,
                    max_items,
                    ..
                } => {
                    let count = sel.len() + usize::from(!custom.is_empty());
                    let min_req = min_items.unwrap_or(usize::from(field.required));
                    if count < min_req {
                        return Err((idx, format!("第 {} 题请至少选择 {min_req} 项", idx + 1)));
                    }
                    if let Some(max_req) = max_items
                        && count > *max_req
                    {
                        return Err((idx, format!("第 {} 题最多选择 {max_req} 项", idx + 1)));
                    }
                }
                ElicitationFieldKind::Text { .. } => {
                    if field.required && custom.is_empty() {
                        return Err((idx, format!("第 {} 题不能为空", idx + 1)));
                    }
                }
                ElicitationFieldKind::Number { integer, .. } => {
                    if custom.is_empty() {
                        if field.required {
                            return Err((idx, format!("第 {} 题请输入数字", idx + 1)));
                        }
                    } else if *integer {
                        if custom.parse::<i64>().is_err() {
                            return Err((idx, format!("第 {} 题需要填写整数", idx + 1)));
                        }
                    } else if custom.parse::<f64>().ok().filter(|n| n.is_finite()).is_none() {
                        return Err((idx, format!("第 {} 题需要填写有效数字", idx + 1)));
                    }
                }
                ElicitationFieldKind::Boolean { .. } => {}
            }
        }
        Ok(())
    }
}

impl App {
    /// 打开前台 `ask_user` 提问抽屉，并在无顶层弹窗阻挡时自动聚焦自由输入框或交互表单。
    ///
    /// 参数:
    /// - `req`: 服务端下发的提问请求
    pub(crate) fn open_agent_elicitation(&mut self, req: ElicitationRequest) {
        let record = QuestionRecord::pending_from_request(&req);
        self.agent.transcript.attach_pending_question(record);
        let state = ElicitationModalState::new(req);
        let auto_focus = self.agent.modal.is_none()
            && (state.editing_custom || matches!(self.focus, Focus::Agent(_)));
        self.agent.elicitation = Some(state);
        if auto_focus {
            self.focus = Focus::Agent(super::AgentFocus::Modal);
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 清理已由对端或回合终结解决的挂起提问抽屉，并在焦点仍位于提问框时自动交还主输入台。
    ///
    /// 参数:
    /// - `call_id`: 传入 `Some(id)` 时仅匹配 `elicitation_id == id`；传入 `None` 时无条件清理
    pub(crate) fn clear_agent_elicitation_if_matches(&mut self, call_id: Option<&str>) {
        if self.agent.elicitation.as_ref().is_some_and(|el| el.review.is_some()) {
            return;
        }
        let should_clear = match (self.agent.elicitation.as_ref(), call_id) {
            (Some(el), Some(cid)) => el.req.elicitation_id == cid,
            (Some(_), None) => true,
            (None, _) => false,
        };
        if !should_clear {
            return;
        }
        self.agent.elicitation = None;
        if self.agent.modal.is_none() && self.focus == Focus::Agent(super::AgentFocus::Modal) {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
        }
        self.sync_worker_questions();
    }

    /// 在 `ask_user` 提问表单多题之间前后翻题。
    pub(crate) fn step_agent_elicitation(&mut self, delta: isize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        if el.req.fields.is_empty() {
            return;
        }
        let len = el.req.fields.len() as isize;
        el.field_index = (el.field_index as isize + delta).rem_euclid(len) as usize;
        el.editing_custom = ElicitationModalState::field_prefers_text_input(el.current_field());
        if el.editing_custom && self.agent.modal.is_none() {
            self.focus = Focus::Agent(super::AgentFocus::Modal);
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 切换 Elicitation 当前题目中指定选项的选中态；单选模式可直接点击即选中。
    pub(crate) fn elicitation_toggle_option(&mut self, option_idx: usize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        let fidx = el.field_index;
        let Some(field) = el.req.fields.get(fidx) else {
            return;
        };
        let custom_idx = el.custom_option_index(fidx);
        if el.review.is_some() && option_idx >= custom_idx {
            return;
        }
        if option_idx == custom_idx {
            el.editing_custom = true;
            if let Some(c) = el.cursors.get_mut(fidx) {
                *c = option_idx;
            }
            self.focus = Focus::Agent(super::AgentFocus::Modal);
            self.reset_blink();
            self.request_redraw();
            return;
        }
        el.editing_custom = false;
        if let Some(c) = el.cursors.get_mut(fidx) {
            *c = option_idx;
        }
        match &field.kind {
            ElicitationFieldKind::MultiSelect { .. } => {
                let set = &mut el.selections[fidx];
                if set.contains(&option_idx) {
                    set.remove(&option_idx);
                } else {
                    set.insert(option_idx);
                }
            }
            _ => {
                el.selections[fidx].clear();
                el.selections[fidx].insert(option_idx);
            }
        }
        if self.agent.modal.is_none() {
            self.focus = Focus::Agent(super::AgentFocus::Modal);
        }
        self.request_redraw();
    }

    /// 处理焦点位于提问抽屉（`AgentFocus::Modal` 且无全局模态弹窗）时的键盘输入。
    ///
    /// 参数:
    /// - `event`: Winit 按键事件
    /// - `base`: 归一化小写按键名
    /// - `cmd`: 是否按下 Ctrl/Cmd
    /// - `shift`: 是否按下 Shift
    ///
    /// 返回:
    /// - 若由提问抽屉消费了该按键则返回 `true`
    pub(crate) fn handle_agent_elicitation_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
        shift: bool,
    ) -> bool {
        if self.agent.modal.is_some() || self.agent.elicitation.is_none() {
            return false;
        }
        let (editing_custom, has_options, field_idx, total_fields, opt_count) = {
            let Some(el) = self.agent.elicitation.as_ref() else {
                return false;
            };
            let opt_n = el.custom_option_index(el.field_index);
            (
                el.editing_custom,
                opt_n > 0,
                el.field_index,
                el.req.fields.len(),
                opt_n,
            )
        };

        let review = self.agent.elicitation.as_ref().is_some_and(|el| el.review.is_some());
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if editing_custom && has_options {
                    if let Some(el) = &mut self.agent.elicitation {
                        el.editing_custom = false;
                    }
                    self.request_redraw();
                } else {
                    self.submit_agent_elicitation(false);
                }
                true
            }
            Key::Named(NamedKey::Tab) => {
                if total_fields > 1 {
                    self.step_agent_elicitation(if shift { -1 } else { 1 });
                } else if has_options && !review {
                    if let Some(el) = &mut self.agent.elicitation {
                        el.editing_custom = !el.editing_custom;
                    }
                    self.reset_blink();
                    self.request_redraw();
                }
                true
            }
            Key::Named(NamedKey::Enter) if !shift => {
                // 多题场景下未到末题时按 Enter 自动跳到下一题，到达末题再提交整份表单
                if field_idx + 1 < total_fields {
                    let current_ok = self
                        .agent
                        .elicitation
                        .as_ref()
                        .is_some_and(|el| el.is_field_answered(field_idx));
                    if current_ok {
                        self.step_agent_elicitation(1);
                        return true;
                    }
                }
                self.submit_agent_elicitation(true);
                true
            }
            Key::Named(NamedKey::ArrowUp) if !editing_custom && has_options => {
                if let Some(el) = &mut self.agent.elicitation
                    && let Some(c) = el.cursors.get_mut(field_idx)
                {
                    let slots = opt_count + usize::from(!review);
                    *c = (*c + slots - 1) % slots;
                }
                self.request_redraw();
                true
            }
            Key::Named(NamedKey::ArrowDown) if !editing_custom && has_options => {
                if let Some(el) = &mut self.agent.elicitation
                    && let Some(c) = el.cursors.get_mut(field_idx)
                {
                    let slots = opt_count + usize::from(!review);
                    *c = (*c + 1) % slots;
                }
                self.request_redraw();
                true
            }
            Key::Named(NamedKey::Space) if !editing_custom && has_options => {
                let cursor = self
                    .agent
                    .elicitation
                    .as_ref()
                    .and_then(|el| el.cursors.get(field_idx).copied())
                    .unwrap_or(0);
                self.elicitation_toggle_option(cursor);
                true
            }
            _ if !editing_custom
                && !cmd
                && has_options
                && base.len() == 1
                && base.as_bytes()[0].is_ascii_digit() =>
            {
                let d = (base.as_bytes()[0] - b'0') as usize;
                if d >= 1 && d <= opt_count {
                    self.elicitation_toggle_option(d - 1);
                    return true;
                }
                false
            }
            _ => {
                if editing_custom {
                    self.on_key_field(event, base, cmd);
                    return true;
                }
                false
            }
        }
    }

    /// 提交当前 Elicitation 问答表单（`accept`）或拒绝（`cancel`）。
    ///
    /// 参数:
    /// - `accept`: `true` 表示校验并提交用户答案；`false` 表示取消本次提问
    pub(crate) fn submit_agent_elicitation(&mut self, accept: bool) {
        if accept
            && let Some(el) = self.agent.elicitation.as_mut()
            && let Err((bad_idx, msg)) = el.validate()
        {
            el.field_index = bad_idx;
            el.editing_custom =
                ElicitationModalState::field_prefers_text_input(el.current_field());
            if el.editing_custom && self.agent.modal.is_none() {
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
            }
            self.agent.push_toast(msg, true);
            self.request_redraw();
            return;
        }

        let Some(el) = self.agent.elicitation.take() else {
            return;
        };
        if el.review.is_some() {
            self.submit_worker_question(el, accept);
            return;
        }
        let top_message = if el.req.fields.is_empty()
            || !is_generic_elicitation_message(&el.req.message)
        {
            el.req.message.trim().to_string()
        } else {
            String::new()
        };

        if !accept {
            if let Some(host) = &self.agent.host {
                host.send(AcpCommand::AnswerElicitation {
                    rpc_id: el.req.rpc_id,
                    action: "cancel".into(),
                    content: None,
                });
            }
            let cancelled_items: Vec<QuestionRecordItem> = el
                .req
                .fields
                .iter()
                .map(|field| QuestionRecordItem {
                    question: field.title.clone(),
                    description: field.description.clone(),
                    options: Vec::new(),
                    answer: QuestionAnswer::Cancelled,
                })
                .collect();
            self.agent.transcript.record_question_answer(QuestionRecord {
                message: top_message,
                url: el.req.url,
                pending: false,
                cancelled: true,
                items: cancelled_items,
                raw_output: None,
            });
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.sync_worker_questions();
            self.request_redraw();
            return;
        }

        let mut content = Map::new();
        let mut records = Vec::new();
        for (i, field) in el.req.fields.iter().enumerate() {
            let sel = &el.selections[i];
            let custom = el.custom_inputs[i].text().trim().to_string();
            let (option_labels, answer) = match &field.kind {
                ElicitationFieldKind::MultiSelect { options: opts, .. } => {
                    let mut picked_vals = Vec::new();
                    let mut picked_labels = Vec::new();
                    for &idx in sel {
                        if let Some(o) = opts.get(idx) {
                            picked_vals.push(o.value.clone());
                            picked_labels.push(o.label.clone());
                        }
                    }
                    if !custom.is_empty() {
                        if let Some(other_key) = &field.other_key {
                            content.insert(other_key.clone(), Value::String(custom.clone()));
                            if let Some(other_opt) =
                                opts.iter().find(|o| o.value.eq_ignore_ascii_case("other"))
                                && !picked_vals.iter().any(|v| v == &other_opt.value)
                            {
                                picked_vals.push(other_opt.value.clone());
                            }
                        } else {
                            picked_vals.push(custom.clone());
                        }
                        picked_labels.push(custom.clone());
                    }
                    if !picked_vals.is_empty() || field.required {
                        content.insert(
                            field.key.clone(),
                            Value::Array(picked_vals.into_iter().map(Value::String).collect()),
                        );
                    }
                    let labels: Vec<String> = opts.iter().map(|o| o.label.clone()).collect();
                    (labels, QuestionAnswer::Selected(picked_labels))
                }
                ElicitationFieldKind::SingleSelect(opts) => {
                    let mut picked_labels = Vec::new();
                    let chosen_opt = sel.iter().next().and_then(|&idx| opts.get(idx));
                    if let Some(o) = chosen_opt {
                        content.insert(field.key.clone(), Value::String(o.value.clone()));
                        picked_labels.push(o.label.clone());
                    }
                    if !custom.is_empty() {
                        if let Some(other_key) = &field.other_key {
                            content.insert(other_key.clone(), Value::String(custom.clone()));
                            if chosen_opt.is_none()
                                && let Some(other_opt) =
                                    opts.iter().find(|o| o.value.eq_ignore_ascii_case("other"))
                            {
                                content.insert(
                                    field.key.clone(),
                                    Value::String(other_opt.value.clone()),
                                );
                            }
                        } else if chosen_opt.is_none() {
                            content.insert(field.key.clone(), Value::String(custom.clone()));
                        }
                        if chosen_opt.is_some() {
                            picked_labels.push(format!("自定义: {custom}"));
                        } else {
                            picked_labels.push(custom.clone());
                        }
                    }
                    let labels: Vec<String> = opts.iter().map(|o| o.label.clone()).collect();
                    let ans = if picked_labels.is_empty() {
                        QuestionAnswer::Unanswered
                    } else {
                        QuestionAnswer::Selected(picked_labels)
                    };
                    (labels, ans)
                }
                ElicitationFieldKind::Boolean { default } => {
                    let b = if sel.is_empty() { *default } else { sel.contains(&0) };
                    content.insert(field.key.clone(), Value::Bool(b));
                    (vec!["是".into(), "否".into()], QuestionAnswer::Boolean(b))
                }
                ElicitationFieldKind::Number { integer, .. } => {
                    let num_val = if *integer {
                        custom
                            .parse::<i64>()
                            .map(Value::from)
                            .unwrap_or_else(|_| Value::String(custom.clone()))
                    } else {
                        custom
                            .parse::<f64>()
                            .ok()
                            .and_then(serde_json::Number::from_f64)
                            .map(Value::Number)
                            .unwrap_or_else(|| Value::String(custom.clone()))
                    };
                    if !custom.is_empty() {
                        content.insert(field.key.clone(), num_val);
                    }
                    (Vec::new(), QuestionAnswer::Text(custom))
                }
                ElicitationFieldKind::Text { .. } => {
                    if !custom.is_empty() {
                        content.insert(field.key.clone(), Value::String(custom.clone()));
                    }
                    (Vec::new(), QuestionAnswer::Text(custom))
                }
            };
            records.push(QuestionRecordItem {
                question: field.title.clone(),
                description: field.description.clone(),
                options: option_labels,
                answer,
            });
        }

        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::AnswerElicitation {
                rpc_id: el.req.rpc_id,
                action: "accept".into(),
                content: Some(Value::Object(content)),
            });
        }
        self.agent.transcript.record_question_answer(QuestionRecord {
            message: top_message,
            url: el.req.url,
            pending: false,
            cancelled: false,
            items: records,
            raw_output: None,
        });
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.sync_worker_questions();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use winc_agent::acp::{ElicitationField, ElicitationFieldKind, ElicitationOption};

    use super::*;

    #[test]
    fn free_text_question_auto_enables_editing_and_validates_required() {
        let mut st = ElicitationModalState::new(ElicitationRequest {
            rpc_id: json!("elicit_1"),
            session_id: "bot_sai-bot-01".into(),
            elicitation_id: "call_1".into(),
            mode: "form".into(),
            message: "需要确认".into(),
            url: None,
            fields: vec![ElicitationField {
                key: "q0".into(),
                title: "请补充说明".into(),
                description: String::new(),
                required: true,
                kind: ElicitationFieldKind::Text {
                    default: String::new(),
                },
                other_key: None,
                other_title: String::new(),
            }],
        });
        assert!(st.editing_custom, "纯文本题必须默认激活编辑态以便用户直接输入");
        assert!(st.validate().is_err(), "必填空文本题禁止静默提交");
        st.custom_inputs[0].set_text("保持现状");
        assert!(st.validate().is_ok());
    }

    #[test]
    fn single_select_custom_input_satisfies_required_validation() {
        let mut st = ElicitationModalState::new(ElicitationRequest {
            rpc_id: json!("elicit_2"),
            session_id: "bot_sai-bot-01".into(),
            elicitation_id: "call_2".into(),
            mode: "form".into(),
            message: "代理需要您的确认以继续".into(),
            url: None,
            fields: vec![ElicitationField {
                key: "q0".into(),
                title: "你说的「收回监控」具体指哪一项？".into(),
                description: String::new(),
                required: true,
                kind: ElicitationFieldKind::SingleSelect(vec![
                    ElicitationOption {
                        value: "保持现状".into(),
                        label: "保持现状".into(),
                        description: String::new(),
                    },
                    ElicitationOption {
                        value: "重新接管".into(),
                        label: "重新接管".into(),
                        description: String::new(),
                    },
                ]),
                other_key: Some("q0_other".into()),
                other_title: "其他补充".into(),
            }],
        });
        assert!(!st.editing_custom);
        assert!(st.validate().is_err());
        st.custom_inputs[0].set_text("接管指定会话");
        assert!(st.is_field_answered(0));
        assert!(st.validate().is_ok());
    }
}
