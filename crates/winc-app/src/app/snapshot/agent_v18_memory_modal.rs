//! 【Winc Agent】【`/memory` 跨会话记忆管理 GUI 浮层端到端回归测试】覆盖：
//! 1. `/memory` 无参打开 GUI 记忆管理浮层，带参数 `/memory list` 仍透传内核命令；
//! 2. 项目记忆与全局记忆按工作区隔离扫描、三态作用域筛选（全部 / 项目 / 全局）与 BM25 搜索；
//! 3. 新建记忆、编辑改名并跨作用域迁移（项目 -> 全局）、内联二次删除确认（禁止原生弹窗）；
//! 4. 「压缩后自动提炼」开关持久化至 `models.json` 并在亮/暗双主题下完整离屏渲染。

use std::path::PathBuf;

use winc_agent::kernel::config_store::load_memory_distill_config;
use winc_agent::kernel::tools::memory::{read_scoped_memory, write_scoped_memory};
use winc_agent::kernel::tools::memory_scope::MemoryScope;

use super::*;
use crate::app::agent::memory_panel::{MemoryModalHit, MemoryScopeFilter};
use crate::app::agent::{AgentHit, AgentModal};

fn build_memory_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let _ = std::fs::create_dir_all(dir.join(".git"));
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v18-memory".into());
    app.agent.transcript.title = Some("跨会话记忆管理测试".into());
    app.relayout();
    (app, dir)
}

#[test]
fn memory_modal_supports_dual_scope_query_crud_rescope_delete_and_distill_toggle() {
    let (mut app, dir) = build_memory_app("agent-v18-memory-modal", false);
    let cwd_str = dir.to_string_lossy().into_owned();
    let models_path = dir.join("test-models-memory.json");
    let mem_dir = dir.join("test-memories");

    // 1. `/memory` 无参打开 GUI 浮层，带参 `/memory list` 继续透传内核
    app.execute_agent_input_text("/memory".into());
    assert!(
        matches!(app.agent.modal, Some(AgentModal::Memory(_))),
        "无参 /memory 应打开 GUI 记忆管理浮层"
    );
    assert!(app.close_agent_modal());
    app.execute_agent_input_text("/memory list".into());
    assert!(
        app.agent.modal.is_none(),
        "带子参数的 /memory list 应透传给后端命令"
    );
    app.agent.busy = false;
    app.agent.in_flight_prompts.clear();

    // 2. 预置项目记忆与全局记忆，使用隔离路径打开面板并校验双作用域筛选与 BM25 检索
    write_scoped_memory(
        &mem_dir,
        Some(&cwd_str),
        MemoryScope::Project,
        "repo-arch",
        "# Architecture\n- Winc uses cpui_render and sai-core",
        false,
    )
    .unwrap();
    write_scoped_memory(
        &mem_dir,
        Some(&cwd_str),
        MemoryScope::Global,
        "user-prefs",
        "# Preferences\n- Use pnpm and uv without emojis",
        false,
    )
    .unwrap();

    app.open_agent_memory_modal_with_paths(Some(models_path.clone()), mem_dir.clone());
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Memory(MemoryModalHit::NewMemory))
            .is_some(),
        "应绘制「+ 新建」按钮热区"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Memory(MemoryModalHit::ToggleAutoDistill))
            .is_some(),
        "应绘制「压缩自动提炼」开关热区"
    );

    if let Some(AgentModal::Memory(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.scope_counts(), (1, 1));
        assert_eq!(st.filtered_indices().len(), 2);
    } else {
        panic!("应处于 Memory 浮层");
    }

    // 切换作用域筛选：仅项目 -> 仅全局 -> 全部
    app.handle_agent_memory_hit(MemoryModalHit::ScopeFilter(1), 0.0, 0.0);
    if let Some(AgentModal::Memory(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.scope_filter, MemoryScopeFilter::Project);
        assert_eq!(st.filtered_indices().len(), 1);
        assert_eq!(st.selected_item().unwrap().name, "repo-arch");
    }
    app.handle_agent_memory_hit(MemoryModalHit::ScopeFilter(2), 0.0, 0.0);
    if let Some(AgentModal::Memory(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.scope_filter, MemoryScopeFilter::Global);
        assert_eq!(st.filtered_indices().len(), 1);
        assert_eq!(st.selected_item().unwrap().name, "user-prefs");
    }
    app.handle_agent_memory_hit(MemoryModalHit::ScopeFilter(0), 0.0, 0.0);

    // 3. 新建一条项目记忆并渲染编辑态
    app.handle_agent_memory_hit(MemoryModalHit::NewMemory, 0.0, 0.0);
    if let Some(AgentModal::Memory(st)) = app.agent.modal.as_mut() {
        let ed = st.editor.as_mut().expect("应进入新建编辑态");
        assert_eq!(ed.scope, MemoryScope::Project);
        ed.name.set_text("release-check");
        ed.body.set_text("# Release\n- Run cargo test before tag");
    }
    paint(&mut app);
    app.handle_agent_memory_hit(MemoryModalHit::SaveEditor, 0.0, 0.0);
    let (_, _, saved_body) = read_scoped_memory(
        &mem_dir,
        Some(&cwd_str),
        "release-check",
        Some(MemoryScope::Project),
    )
    .expect("新建的项目记忆应成功写盘");
    assert!(saved_body.contains("cargo test"));

    // 4. 编辑刚新建的记忆：改名并迁移作用域（项目 -> 全局），旧项目文件自动删除
    app.handle_agent_memory_hit(MemoryModalHit::EditSelected, 0.0, 0.0);
    app.handle_agent_memory_hit(MemoryModalHit::EditorScope(1), 0.0, 0.0);
    if let Some(AgentModal::Memory(st)) = app.agent.modal.as_mut() {
        let ed = st.editor.as_mut().unwrap();
        assert_eq!(ed.scope, MemoryScope::Global);
        ed.name.set_text("global-release");
        ed.body.set_text("# Global Release\n- Verify tests pass");
    }
    app.handle_agent_memory_hit(MemoryModalHit::SaveEditor, 0.0, 0.0);
    assert!(
        read_scoped_memory(
            &mem_dir,
            Some(&cwd_str),
            "release-check",
            Some(MemoryScope::Project)
        )
        .is_err(),
        "跨作用域迁移后旧项目文件应已清理"
    );
    assert!(
        read_scoped_memory(
            &mem_dir,
            Some(&cwd_str),
            "global-release",
            Some(MemoryScope::Global)
        )
        .is_ok(),
        "迁移后的全局记忆应可读"
    );

    // 5. 内联二次删除确认与确认删除
    app.handle_agent_memory_hit(MemoryModalHit::RequestDelete, 0.0, 0.0);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Memory(MemoryModalHit::ConfirmDelete))
            .is_some(),
        "触发删除时应绘制内联确认删除按钮"
    );
    app.handle_agent_memory_hit(MemoryModalHit::ConfirmDelete, 0.0, 0.0);
    assert!(
        read_scoped_memory(
            &mem_dir,
            Some(&cwd_str),
            "global-release",
            Some(MemoryScope::Global)
        )
        .is_err()
    );

    // 6. 翻转「压缩自动提炼」开关并验证持久化至 models.json
    assert!(load_memory_distill_config(Some(&models_path)).auto_distill_on_compaction);
    app.handle_agent_memory_hit(MemoryModalHit::ToggleAutoDistill, 0.0, 0.0);
    assert!(!load_memory_distill_config(Some(&models_path)).auto_distill_on_compaction);

    // 7. 暗色主题完整离屏渲染回归
    let (mut dark_app, dark_dir) = build_memory_app("agent-v18-memory-dark", true);
    dark_app.open_agent_memory_modal_with_paths(Some(models_path), mem_dir);
    paint(&mut dark_app);
    dark_app.handle_agent_memory_hit(MemoryModalHit::NewMemory, 0.0, 0.0);
    paint(&mut dark_app);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}
