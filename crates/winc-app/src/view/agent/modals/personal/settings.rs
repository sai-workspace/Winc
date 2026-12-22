//! 【Winc Agent】【设置】工作区常用配置与完整设置导航。
use super::*;
use winc_layout::Setting;

/// 【Winc Agent】【偏好设置】按当前实际配置将分组开关和高级入口绘制到 pane，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>) {
    pane.title("模型与工具");
    let model = pane.app.current_agent_composer_model_label();
    let effort = pane.app.current_agent_effort_label().unwrap_or_default();
    pane.caption(&format!(
        "{model}   {effort}   ·   {}",
        pane.app.agent_mode_label()
    ));
    pane.actions(&[
        ("模型与后端", Hit::Action(A::Link(HubLink::Models)), false),
        ("系统提示词", Hit::Action(A::Link(HubLink::Prompt)), false),
        ("代码沙箱", Hit::Action(A::Link(HubLink::Code)), false),
    ]);
    pane.end();
    pane.title("Bot 设置");
    pane.caption("选择 Bot，管理权限、项目、记忆、连接器与通知。");
    pane.actions(&[("管理 Bot", Hit::Action(A::Link(HubLink::Bots)), false)]);
    pane.end();
    pane.title("对话");
    switch(
        pane,
        Setting::AgentSubmitWithEnter,
        "按 Enter 发送",
        "关闭后使用 Shift + Enter 发送",
    );
    let context = Setting::AgentAutoAttachActive;
    switch(
        pane,
        context,
        context.label(),
        context.description().as_deref().unwrap_or_default(),
    );
    switch(
        pane,
        Setting::AgentBridgeWincAi,
        "共享 IDE 模型配置",
        "使用 Winc 的 AI 配置作为默认供应商",
    );
    pane.title("工作区");
    switch(
        pane,
        Setting::GitModule,
        "Git 版本管理",
        "启用仓库扫描、改动列表及提交历史",
    );
    switch(
        pane,
        Setting::GitInlineBlame,
        "显示行提交信息",
        "在当前代码行旁显示最近的修改记录",
    );
    switch(
        pane,
        Setting::PreviewOnClick,
        "单击预览文件",
        "在预览标签中打开，双击保留标签",
    );
    switch(
        pane,
        Setting::WordWrap,
        "编辑器自动换行",
        "长行按可用宽度折行",
    );
    switch(
        pane,
        Setting::SmoothScrolling,
        "平滑滚动",
        "滚动时平滑移动列表和正文",
    );
    switch(
        pane,
        Setting::RestoreFolder,
        "恢复上次目录",
        "启动时重新打开工作区",
    );
    pane.y += 10.0;
    pane.actions(&[("打开完整设置", Hit::Action(A::Link(HubLink::All)), false)]);
}

/// 【Winc Agent】【设置项】读取 key 对应状态，在 pane 中绘制名称 name 和说明 hint，无返回值。
fn switch(pane: &mut Pane<'_, '_>, key: Setting, name: &str, hint: &str) {
    let r = pane.row(57.0);
    let on = pane.app.switch_on(key);
    pane.toggle(r, name, hint, on, Hit::Action(A::Setting(SettingKey(key))));
}
