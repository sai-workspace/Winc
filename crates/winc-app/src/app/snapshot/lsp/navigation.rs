//! 【语言服务】【跨项目跳转】验证外部定义与项目服务器的生命周期。

use super::*;

/// 提供含两条服务器命令的项目，以及定义指向的外部项目。
fn external_definition_app(name: &str) -> (App, PathBuf, PathBuf, PathBuf, PathBuf) {
    let (mut app, source, _, trace) = server_app(name, false);
    let project = sample_folder(&format!("{name}-project"));
    let uri = winc_lsp::file_uri(&project.join("short.rs")).unwrap();
    let other_trace = source.join("other-messages.jsonl");
    let commands = app.config.lsp_commands.get_mut("rust").unwrap();
    let other = (commands[0].line).replace(trace.to_str().unwrap(), other_trace.to_str().unwrap());
    commands[0].line.push_str(&format!(" \"{uri}\""));
    commands.push(other.into());
    app.config.lsp_auto_start = Some(true);
    next_run(&mut app);
    let source_id = app.editor.active().unwrap().id;
    app.probe_lsp(source_id, false);
    let file = source.join("short.rs");
    wait_for(&mut app, |_| {
        opened_on(&trace, &source, &file) && opened_on(&other_trace, &source, &file)
    });
    (app, source, project, trace, other_trace)
}

/// 依赖随来源重启；配置更新取消旧的重启，直到目标项目被明确选用。
#[test]
fn external_definition_uses_only_its_source_until_the_project_is_started() {
    use crate::app::input::context_menu::MenuCommand;

    let (mut app, source, project, trace, other_trace) =
        external_definition_app("lsp-definition-source");
    let path = project.join("short.rs");
    let original = source.join("short.rs");

    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&path)
            && opened_on(&trace, &source, &path)
    });
    let id = app.editor.active().unwrap().id;
    app.run_lsp_command(MenuCommand::LspRestart, id);
    wait_for(&mut app, |_| {
        starts(&trace) == 2 && opened_on(&trace, &source, &path)
    });

    app.run_lsp_command(MenuCommand::LspRestart, id);
    let mut config = app.config.clone();
    config.lsp_auto_start = Some(false);
    config
        .lsp_servers
        .entry("fake-ls".into())
        .or_default()
        .env
        .insert("FAKE_LEVEL".into(), "2".into());
    app.adopt_config(config.clone());
    wait_for(&mut app, |app| !app.lsp_running());
    assert_eq!((starts(&trace), starts(&other_trace)), (2, 1));

    config.lsp_auto_start = Some(true);
    app.adopt_config(config);
    app.auto_start_lsp();
    wait_for(&mut app, |_| {
        opened_on(&trace, &source, &original) && opened_on(&other_trace, &source, &original)
    });
    assert!(!app.editor.document(id).unwrap().lsp_attached());
    assert_eq!((starts(&trace), starts(&other_trace)), (3, 2));
    assert!(app.notices.is_empty());

    // 在同一项目的另一标签明确启动，依赖标签随项目恢复，而不再复用旧来源。
    app.config.lsp_auto_start = Some(false);
    app.open_path(&project.join("src/main.rs"));
    let sibling = app.editor.active().unwrap().id;
    // 查找重新进行时，当前标签可能只有导航记录，还没有可用的查找结果。
    app.forget_lsp_probes();
    app.run_lsp_command(MenuCommand::LspStart, sibling);
    wait_for(&mut app, |_| {
        opened_on(&trace, &project, &path) && opened_on(&other_trace, &project, &path)
    });
    assert_eq!((starts(&trace), starts(&other_trace)), (4, 3));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(project).unwrap();
}

#[test]
fn external_definition_reuses_its_source_with_project_initialization_options() {
    let (mut app, source, _, trace) = server_app("lsp-options-navigation", false);
    let target = sample_folder("lsp-options-target");
    let path = target.join("short.rs");
    let uri = winc_lsp::file_uri(&path).unwrap();
    app.config.lsp_commands.get_mut("rust").unwrap()[0]
        .line
        .push_str(&format!(" \"{uri}\""));
    let options = winc_config::project_config_path(&source);
    std::fs::create_dir_all(options.parent().unwrap()).unwrap();
    std::fs::write(
        &options,
        r#"{"lsp":{"servers":{"fake-ls":{"initializationOptions":{"fixture":true}}}}}"#,
    )
    .unwrap();
    next_run(&mut app);
    app.config.lsp_auto_start = Some(true);
    app.read_lsp_project(source.clone(), None);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    assert!(!app.lsp_running());
    app.run_top_notice_action();
    wait_for(&mut app, |_| {
        opened_on(&trace, &source, &source.join("short.rs"))
    });
    assert!(
        std::fs::read_to_string(&trace)
            .unwrap()
            .contains(r#""initializationOptions":{"fixture":true}"#)
    );

    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |_| {
        opened_on(&trace, &source, &path) || opened_on(&trace, &target, &path)
    });
    assert!(opened_on(&trace, &source, &path));
    assert_eq!(starts(&trace), 1);

    let id = app.editor.active().unwrap().id;
    std::fs::write(
        &options,
        r#"{"lsp":{"servers":{"fake-ls":{"initializationOptions":{"fixture":false}}}}}"#,
    )
    .unwrap();
    app.lsp_projects_changed(true, std::slice::from_ref(&options));
    wait_for(&mut app, |app| !app.lsp_running());
    assert!(!app.editor.document(id).unwrap().lsp_attached());
    assert!(methods(&trace).iter().any(|method| method == "shutdown"));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(target).unwrap();
}

#[test]
fn adding_the_first_project_options_retires_the_borrowed_default_process() {
    use crate::app::NoticeAction;

    let (mut app, source, _, trace) = server_app("lsp-add-project-options", false);
    let target = sample_folder("lsp-add-project-options-target");
    let path = target.join("short.rs");
    let uri = winc_lsp::file_uri(&path).unwrap();
    let original = source.join("short.rs");
    app.config.lsp_commands.get_mut("rust").unwrap()[0]
        .line
        .push_str(&format!(" \"{uri}\""));
    app.read_lsp_project(source.clone(), None);
    next_run(&mut app);
    app.config.lsp_auto_start = Some(true);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    wait_for(&mut app, |_| opened_on(&trace, &source, &original));
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&path)
            && opened_on(&trace, &source, &path)
    });
    let external = app.editor.active().unwrap().id;
    let options = winc_config::project_config_path(&source);
    std::fs::create_dir_all(options.parent().unwrap()).unwrap();
    std::fs::write(
        &options,
        r#"{"lsp":{"servers":{"fake-ls":{"initializationOptions":{"fixture":true}}}}}"#,
    )
    .unwrap();
    app.lsp_projects_changed(true, std::slice::from_ref(&options));
    wait_for(&mut app, |app| !app.lsp_running());
    assert!(methods(&trace).iter().any(|method| method == "shutdown"));
    assert!(!app.editor.document(external).unwrap().lsp_attached());
    assert!(app.notices.cards().iter().any(|card| card.live()
        && matches!(&card.action,
        Some(NoticeAction::EnableLsp(key)) if key.root == source && key.project.is_some())));
    assert_eq!(starts(&trace), 1);
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(target).unwrap();
}

#[test]
fn starting_a_second_server_keeps_the_borrowed_server_while_awaiting_approval() {
    use crate::app::{NoticeAction, input::context_menu::MenuCommand};

    let (mut app, source, key, trace) = server_app("lsp-mixed-navigation-confirmation", false);
    let target = sample_folder("lsp-mixed-navigation-target");
    let path = target.join("short.rs");
    let uri = winc_lsp::file_uri(&path).unwrap();
    let other_trace = source.join("other.jsonl");
    let other_program = source.join("other-ls");
    winc_backend::testing::write_script(&other_program, SERVER);
    let commands = app.config.lsp_commands.get_mut("rust").unwrap();
    let alt = commands[0]
        .line
        .replace(
            key.program.to_str().unwrap(),
            other_program.to_str().unwrap(),
        )
        .replace(trace.to_str().unwrap(), other_trace.to_str().unwrap());
    commands[0].line.push_str(&format!(" \"{uri}\""));
    commands.push(alt.into());
    let options = winc_config::project_config_path(&target);
    std::fs::create_dir_all(options.parent().unwrap()).unwrap();
    std::fs::write(
        &options,
        r#"{"lsp":{"servers":{"fake-ls":{"settings":{"fixture":true}}}}}"#,
    )
    .unwrap();
    app.read_lsp_project(target.clone(), None);
    next_run(&mut app);
    app.config.lsp_auto_start = Some(true);
    let id = app.editor.active().unwrap().id;
    app.probe_lsp(id, false);
    let original = source.join("short.rs");
    wait_for(&mut app, |_| {
        opened_on(&trace, &source, &original) && opened_on(&other_trace, &source, &original)
    });
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&path)
            && opened_on(&trace, &source, &path)
    });
    let id = app.editor.active().unwrap().id;
    app.run_lsp_command(MenuCommand::LspStart, id);
    let offer = app
        .notices
        .cards()
        .iter()
        .find(|card| {
            card.live()
                && matches!(&card.action,
        Some(NoticeAction::EnableLsp(key)) if key.root == target && key.project.is_some())
        })
        .unwrap()
        .id;
    wait_for(&mut app, |_| opened_on(&other_trace, &target, &path));
    assert!(opened_on(&trace, &source, &path));
    assert_eq!(starts(&trace), 1);
    app.run_notice_action(offer);
    wait_for(&mut app, |_| {
        opened_on(&trace, &target, &path) && !opened_on(&trace, &source, &path)
    });
    assert!(opened_on(&other_trace, &target, &path));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(target).unwrap();
}

#[test]
fn confirming_a_navigation_targets_project_options_starts_its_server() {
    use crate::app::{NoticeAction, input::context_menu::MenuCommand};

    let (mut app, source, target, trace, _) =
        external_definition_app("lsp-enable-navigation-target");
    let config = winc_config::project_config_path(&target);
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(
        &config,
        r#"{"lsp":{"servers":{"fake-ls":{"settings":{"fixture":true}}}}}"#,
    )
    .unwrap();
    app.read_lsp_project(target.clone(), None);
    let path = target.join("short.rs");
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&path)
            && opened_on(&trace, &source, &path)
    });
    let id = app.editor.active().unwrap().id;
    app.run_lsp_command(MenuCommand::LspStart, id);
    assert!(app.editor.document(id).unwrap().lsp_attached());
    assert!(opened_on(&trace, &source, &path));
    let uri = winc_lsp::file_uri(&path).unwrap();
    let notice = app
        .notices
        .cards()
        .iter()
        .find(|notice| {
            notice.live()
                && matches!(&notice.action, Some(NoticeAction::EnableLsp(key))
                    if key.root == target && key.project.is_some()
                        && key.args.last().and_then(|arg| arg.to_str()) == Some(uri.as_str()))
        })
        .unwrap()
        .id;
    app.run_notice_action(notice);
    wait_for(&mut app, |_| {
        opened_on(&trace, &target, &path) && !opened_on(&trace, &source, &path)
    });
    assert!(!app.state.lsp.approved.is_empty());
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(target).unwrap();
}

/// 保留目标已运行的其他命令，同时复用来源；明确选择本项目时不重新启动现有进程。
#[test]
fn external_definition_keeps_other_running_servers_and_can_adopt_its_project() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};

    let (mut app, source, project, trace, other_trace) =
        external_definition_app("lsp-definition-with-project-server");
    let other = app.config.lsp_commands["rust"][1].clone();
    app.config.lsp_commands.insert("c".into(), vec![other]);
    let c = project.join("helper.c");
    std::fs::write(&c, "int main(void) { return 0; }\n").unwrap();
    app.open_path(&c);
    wait_for(&mut app, |_| opened_on(&other_trace, &project, &c));

    app.open_path(&source.join("short.rs"));
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    let path = project.join("short.rs");
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&path)
            && opened_on(&trace, &source, &path)
            && opened_on(&other_trace, &project, &path)
    });
    let id = app.editor.active().unwrap().id;
    assert_eq!((starts(&trace), starts(&other_trace)), (1, 2));

    app.open_path(&c);
    let other = app.editor.active().unwrap().id;
    app.run_lsp_command(MenuCommand::LspStart, other);
    let sibling = project.join("src/main.rs");
    app.open_path(&sibling);
    wait_for(&mut app, |_| opened_on(&trace, &project, &sibling));
    assert!(opened_on(&trace, &source, &path));
    app.open_path(&path);
    assert!(
        app.lsp_menu(id, true)
            .iter()
            .any(|entry| matches!(entry, MenuEntry::Item(MenuCommand::LspStart, true)))
    );
    app.run_lsp_command(MenuCommand::LspStart, id);
    wait_for(&mut app, |_| {
        opened_on(&trace, &project, &path)
            && opened_on(&other_trace, &project, &path)
            && !opened_on(&trace, &source, &path)
    });
    assert_eq!((starts(&trace), starts(&other_trace)), (2, 2));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(project).unwrap();
}

/// 优先使用目标项目已运行的同类服务器，这次导航仍不得启动或询问其他命令。
#[test]
fn navigation_to_a_running_project_server_does_not_offer_other_commands() {
    let (mut app, source, project, trace, other_trace) =
        external_definition_app("lsp-definition-compatible-project-server");
    let compatible = app.config.lsp_commands["rust"][0].clone();
    app.config.lsp_commands.insert("c".into(), vec![compatible]);
    let c = project.join("helper.c");
    std::fs::write(&c, "int main(void) { return 0; }\n").unwrap();
    app.open_path(&c);
    wait_for(&mut app, |_| opened_on(&trace, &project, &c));

    app.config.lsp_auto_start = Some(false);
    app.open_path(&source.join("short.rs"));
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    let target = project.join("short.rs");
    wait_for(&mut app, |app| {
        app.editor.active().unwrap().path.as_ref() == Some(&target)
            && opened_on(&trace, &project, &target)
    });
    assert!(app.notices.is_empty());
    assert!(!opened_on(&trace, &source, &target));
    assert_eq!((starts(&trace), starts(&other_trace)), (2, 1));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(project).unwrap();
}

/// 跳到已经按普通方式打开、尚未读取完的文件时，不改变项目选择。
#[test]
fn navigation_keeps_the_project_of_a_file_already_loading() {
    let (mut app, source, project, trace, other_trace) =
        external_definition_app("lsp-definition-already-loading");
    let path = project.join("short.rs");
    let index = app.editor.open_tab(&path);
    let id = app.editor.documents[index].id;
    let job = app.editor.begin_load(index).unwrap();
    let ticket = app.disk.loads.tickets.issue(id);

    app.open_path(&source.join("short.rs"));
    app.jump_to(0, 3, 0);
    app.go_to_definition();
    wait_for(&mut app, |app| app.editor.active().unwrap().id == id);
    assert!(app.editor.active().unwrap().is_pending());
    app.disk
        .loads
        .results
        .0
        .send((id, ticket, job.run()))
        .unwrap();
    app.poll_loads();
    wait_for(&mut app, |_| {
        opened_on(&trace, &project, &path) && opened_on(&other_trace, &project, &path)
    });
    assert_eq!((starts(&trace), starts(&other_trace)), (2, 2));
    finish_server_fixture(app, source);
    std::fs::remove_dir_all(project).unwrap();
}
