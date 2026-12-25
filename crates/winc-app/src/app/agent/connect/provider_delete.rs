//! 【Winc Agent】【供应商移除】确认并删除已保存的本地供应商配置。

use std::path::Path;

use crate::app::agent::modals::AgentModal;
use crate::app::{App, UserEvent};
use winc_agent::provider_store::delete_local_provider;
use winc_i18n::t;

impl App {
    /// 为当前编辑中的本地供应商弹出删除确认。
    ///
    /// 参数:
    /// - 无。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn connect_delete_current_provider(&mut self) {
        // 1. 读取当前编辑页对应的已保存供应商和配置路径
        let target = match &self.agent.modal {
            Some(AgentModal::Connect(state)) => state
                .editor
                .as_ref()
                .and_then(|editor| editor.original_id.clone())
                .map(|id| (state.models_path.clone(), id)),
            _ => None,
        };
        let Some((path, id)) = target else {
            return;
        };
        let message = t!("agent-provider-delete-confirm", id = id.clone());
        let detail = t!("agent-provider-delete-confirm-detail");
        let action = t!("agent-provider-delete-action");
        // 2. 等待确认后再向事件循环提交删除请求
        self.show_confirm(&message, &detail, action, move |confirmed| {
            confirmed.then(|| UserEvent::DeleteLocalProvider {
                path: path.clone(),
                id: id.clone(),
            })
        });
    }

    /// 删除确认过的本地供应商并刷新模型目录。
    ///
    /// 参数:
    /// - `path`: 供应商配置文件路径。
    /// - `id`: 待删除的供应商标识。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn delete_local_provider(&mut self, path: &Path, id: &str) {
        // 1. 删除本地配置并处理内核、面板与错误反馈
        match delete_local_provider(path, id) {
            Ok(true) => {
                self.notify_builtin_reload_models(None);
                if let Some(AgentModal::Connect(state)) = &mut self.agent.modal
                    && state.models_path.as_path() == path
                {
                    state.reload_snapshot();
                    state.show_directory(super::ProvidersView::List);
                    state.status_note = Some((
                        t!("agent-provider-delete-success", id = id.to_owned()),
                        false,
                    ));
                } else {
                    self.agent.push_toast(
                        t!("agent-provider-delete-success", id = id.to_owned()),
                        false,
                    );
                }
            }
            Ok(false) => self.agent.push_toast(
                t!("agent-provider-delete-missing", id = id.to_owned()),
                true,
            ),
            Err(error) => self.agent.push_toast(
                t!("agent-provider-delete-failed", error = error.to_string()),
                true,
            ),
        }
        self.request_redraw();
    }
}
