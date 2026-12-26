//! 【语言服务】【项目配置】验证配置读取、命令选择和更新。

use std::path::PathBuf;

use super::super::catalog::sample;
use super::*;

#[test]
fn a_failed_content_read_does_not_cache_the_project_file_stamp() {
    let root = std::env::temp_dir().join(format!(
        "winc-lsp-project-read-retry-{}",
        std::process::id()
    ));
    let path = project_config_path(&root);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, r#"{"lsp":{"servers":{"gopls":{"settings":{}}}}}"#).unwrap();
    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    let ticket = app.begin_lsp_project(&root);
    let stamp = ProjectStamp::read(&root);
    assert!(matches!(stamp, ProjectStamp::File(_)));
    assert!(app.accept_lsp_project(&root, &ticket, stamp, None));
    assert!(app.needs_project(&root));
    app.read_lsp_project(root.clone(), None);
    assert!(!app.needs_project(&root));
    std::fs::remove_dir_all(root).unwrap();
}

/// 程序为 `program`、带有 Winc 自己的选项 `own` 的服务器。
fn key(program: &str, own: Option<&str>) -> ServerKey {
    ServerKey {
        root: PathBuf::from("/work"),
        program: PathBuf::from(program),
        args: Vec::new(),
        options: own.map(str::to_owned),
        user_options: None,
        overrides: Vec::new(),
        plugin_env: false,
        project: None,
        env: Vec::new(),
    }
}

#[test]
fn servers_are_named_by_program_without_windows_extensions() {
    assert_eq!(
        server_name(Path::new("/usr/bin/rust-analyzer")),
        "rust-analyzer"
    );
    assert_eq!(server_name(Path::new("C:/llvm/clangd.EXE")), "clangd");
    assert_eq!(
        server_name(Path::new("/npm/pyright-langserver.cmd")),
        "pyright-langserver"
    );
    assert_eq!(server_name(Path::new("/opt/lsp/server.py")), "server.py");
}

#[test]
fn launch_follows_the_settings_of_the_same_server() {
    let mut servers = Servers::new();
    let clangd = LspServer {
        initialization_options: Some(Json::object([("fallbackFlags", Json::Null)])),
        env: BTreeMap::from([("CC".to_owned(), "clang".to_owned())]),
        ..LspServer::default()
    };
    servers.insert("clangd".into(), clangd);
    let configured = key("/bin/clangd", None).configured(&servers, None);
    assert_eq!(
        configured.user_options.as_deref(),
        Some(r#"{"fallbackFlags":null}"#)
    );
    assert_eq!(configured.env, [("CC".to_owned(), "clang".to_owned())]);
    assert!(configured.launches_with(&servers));
    assert!(!key("/bin/clangd", None).launches_with(&servers));
    assert!(key("/bin/gopls", None).launches_with(&servers));
    servers.get_mut("clangd").unwrap().env.clear();
    assert!(!configured.launches_with(&servers));
}

#[test]
fn gopls_enables_semantic_tokens_by_default_and_user_settings_win() {
    let mut servers = Servers::new();
    let gopls = key("/bin/gopls", None);
    assert_eq!(
        gopls
            .initialization_options(default_initialization(sample(), &gopls, || None))
            .as_deref(),
        Some(r#"{"semanticTokens":true}"#)
    );
    assert_eq!(
        settings_of(sample(), &servers, &gopls, || None).as_deref(),
        Some(r#"{"gopls":{"semanticTokens":true}}"#)
    );
    servers.insert(
        "gopls".into(),
        LspServer {
            initialization_options: Some(
                Json::parse(r#"{"semanticTokens":false,"usePlaceholders":true}"#).unwrap(),
            ),
            settings: Some(
                Json::parse(
                    r#"{"gopls":{"semanticTokens":false,"hoverKind":"NoDocumentation"}}"#,
                )
                .unwrap(),
            ),
            ..LspServer::default()
        },
    );
    let configured = key("/bin/gopls", None).configured(&servers, None);
    assert_eq!(
        configured
            .initialization_options(default_initialization(sample(), &configured, || None))
            .as_deref(),
        Some(r#"{"semanticTokens":false,"usePlaceholders":true}"#)
    );
    assert_eq!(
        settings_of(sample(), &servers, &configured, || None).as_deref(),
        Some(r#"{"gopls":{"hoverKind":"NoDocumentation","semanticTokens":false}}"#)
    );
}

#[test]
fn project_options_cannot_replace_launch_commands_or_environment() {
    use winc_config::Config;
    let user = Config::parse(
        r#"{"lsp":{"commands":{"python":["pylsp",{"command":"ruff","args":["server"],"env":{"A":"entry"}}]},
        "servers":{"ruff":{"settings":{"a":{"x":1,"y":2}},"env":{"A":"user","B":"keep"},
        "initializationOptions":{"a":[1,2],"b":3}}}}}"#,
    )
    .0;
    let (project, problems) = Config::parse_at(
        Path::new(".winc/config.json"),
        r#"{"lsp":{"select":{"python":"ruff"},"commands":{"python":"other"},"servers":{"ruff":{
        "command":"other","args":[],"env":{"B":"override"},
        "settings":{"a":{"x":0}},"initializationOptions":{"a":[4]}}}}}"#,
        true,
    );
    let project = project.unwrap();
    let fields: Vec<_> = problems.iter().map(|p| p.field.as_str()).collect();
    for field in [
        "lsp.commands",
        "lsp.servers.ruff.command",
        "lsp.servers.ruff.args",
        "lsp.servers.ruff.env",
    ] {
        assert!(fields.contains(&field), "{fields:?}");
    }
    assert!(project.lsp_commands.is_empty());
    assert!(project.lsp_servers["ruff"].env.is_empty());
    let servers = &user.lsp_servers;
    let mut old = key("/bin/ruff", None);
    let commands = Some(user.lsp_commands["python"].as_slice());
    assert!(matches!(
        select_command(sample(), "python", "other", commands),
        ProjectSelection::Unknown(_)
    ));
    let selected =
        match select_command(sample(), "python", &project.lsp_select["python"], commands) {
            ProjectSelection::Named(cmd) => cmd,
            _ => panic!("期望 Named"),
        };
    assert_eq!(selected, user.lsp_commands["python"][1]);
    old.overrides = selected.env;
    let old = old.configured(servers, None);
    let mut plugin = old.clone();
    plugin.plugin_env = true;
    assert_eq!(plugin.configured(servers, None).env[0].1, "user");
    let options = project_servers(&old.root, project.lsp_servers);
    let launch = old.clone().configured(servers, Some(&options));
    assert_eq!(
        launch.env,
        [("A".into(), "entry".into()), ("B".into(), "keep".into())]
    );
    assert!(launch.launches_with(servers));
    assert_eq!(
        settings_of(sample(), servers, &launch, || None).as_deref(),
        Some(r#"{"a":{"x":0,"y":2}}"#)
    );
    assert_eq!(launch.user_options.as_deref(), Some(r#"{"a":[4],"b":3}"#));

    let mut state = winc_config::LspState::default();
    state.approved.push(old.record());
    assert!(old.may_auto_start(&state, false));
    assert!(!launch.may_auto_start(&state, true));
    prompt::remember_approval(&mut state, &launch.root, &launch.record());
    let configured = |x: u8, a: u8| {
        let source = r#"{"lsp":{"servers":{"other":{"settings":{"k":true}},
            "ruff":{"initializationOptions":{"a":[A]},"settings":{"a":{"x":X}}}}}}"#
            .replace('A', &a.to_string())
            .replace('X', &x.to_string());
        let options = project_servers(&old.root, Config::parse(&source).0.lsp_servers);
        old.clone().configured(servers, Some(&options))
    };
    assert!(configured(0, 4).may_auto_start(&state, true));
    assert!(!configured(1, 4).may_auto_start(&state, true));
    let changed = configured(0, 5);
    assert!(!changed.may_auto_start(&state, true));
    prompt::remember_approval(&mut state, &changed.root, &changed.record());
    assert!(old.approved(&state));
    assert!(changed.approved(&state));
    assert!(!launch.may_auto_start(&state, true));
}

#[test]
fn select_command_returns_environment_for_sentinel_value() {
    assert!(matches!(
        select_command(sample(), "python", winc_config::ENVIRONMENT_SELECT, None),
        ProjectSelection::Environment
    ));
    assert!(matches!(
        select_command(
            sample(),
            "python",
            winc_config::ENVIRONMENT_SELECT,
            Some(&[])
        ),
        ProjectSelection::Environment
    ));
}

#[test]
fn select_command_falls_back_with_unknown_name() {
    // 未配置命令时，服务器表中不存在的名称返回 Unknown。
    assert!(matches!(
        select_command(sample(), "python", "nonexistent-lsp", None),
        ProjectSelection::Unknown(_)
    ));
    // 已配置命令时，名称不在列表中也返回 Unknown。
    use winc_config::Config;
    let user = Config::parse(r#"{"lsp":{"commands":{"python":"pylsp"}}}"#).0;
    let commands = Some(user.lsp_commands["python"].as_slice());
    assert!(matches!(
        select_command(sample(), "python", "pyright-langserver", commands),
        ProjectSelection::Unknown(_)
    ));
}

#[test]
fn user_options_are_merged_with_the_vue_plugin() {
    let own = r#"{"plugins":[{"name":"vue"}],"hostInfo":"winc"}"#;
    let mut key = key("/bin/typescript-language-server", Some(own));
    assert_eq!(
        key.initialization_options(default_initialization(sample(), &key, || None))
            .as_deref(),
        Some(own)
    );
    key.user_options = Some(r#"{"plugins":[{"name":"user"}],"hostInfo":"mine"}"#.into());
    assert_eq!(
        key.initialization_options(default_initialization(sample(), &key, || None))
            .as_deref(),
        Some(r#"{"hostInfo":"mine","plugins":[{"name":"user"},{"name":"vue"}]}"#)
    );
}

#[test]
fn pyright_uses_default_python_path_and_merges_user_settings() {
    let mut servers = Servers::new();
    let pyright = key("C:\\npm\\pyright-langserver.cmd", None);
    let python_json = |path: &str| {
        Json::object([(
            "python",
            Json::object([("pythonPath", Json::String(path.to_owned()))]),
        )])
        .compact()
    };
    assert_eq!(settings_of(sample(), &servers, &pyright, || None), None);
    assert_eq!(
        settings_of(sample(), &servers, &pyright, || Some(
            "/proj/.venv/bin/python".into()
        ))
        .as_deref(),
        Some(python_json("/proj/.venv/bin/python").as_str())
    );
    assert_eq!(
        settings_of(sample(), &servers, &key("/bin/ty", None), || {
            Some("/proj/.venv/bin/python".into())
        })
        .as_deref(),
        Some(r#"{"ty":{"configuration":{"environment":{"python":"/proj/.venv/bin/python"}}}}"#)
    );
    assert_eq!(
        settings_of(sample(), &servers, &key("/bin/pylsp", None), || {
            Some("/proj/.venv/bin/python".into())
        })
        .as_deref(),
        Some(r#"{"pylsp":{"plugins":{"jedi":{"environment":"/proj/.venv/bin/python"}}}}"#)
    );
    // 不需要解释器的服务器不触发惰性解析。
    assert_eq!(
        settings_of(sample(), &servers, &key("/bin/ruff", None), || {
            panic!("non-pyright server should not resolve python")
        }),
        None
    );
    // 用户只配置 analysis 选项时，默认 pythonPath 仍保留；显式指定 pythonPath 时覆盖默认值。
    servers.insert(
        "pyright-langserver".into(),
        LspServer {
            settings: Some(
                Json::parse(r#"{"python":{"analysis":{"typeCheckingMode":"basic"}}}"#).unwrap(),
            ),
            ..LspServer::default()
        },
    );
    assert_eq!(
        settings_of(sample(), &servers, &pyright, || Some(
            "/proj/.venv/bin/python".into()
        ))
        .as_deref(),
        Some(
            r#"{"python":{"analysis":{"typeCheckingMode":"basic"},"pythonPath":"/proj/.venv/bin/python"}}"#
        )
    );
    servers.insert(
        "pyright-langserver".into(),
        LspServer {
            settings: Some(
                Json::parse(r#"{"python":{"pythonPath":"/custom/python"}}"#).unwrap(),
            ),
            ..LspServer::default()
        },
    );
    assert_eq!(
        settings_of(sample(), &servers, &pyright, || Some(
            "/proj/.venv/bin/python".into()
        ))
        .as_deref(),
        Some(r#"{"python":{"pythonPath":"/custom/python"}}"#)
    );

    // 本地目录探测优先 .venv，其次 venv；App::lsp_settings_for 优先 chosen_python，其次子目录/工作区 .venv。
    let root = std::env::temp_dir().join(format!("winc-lsp-venv-{}", std::process::id()));
    let sub = root.join("pkg");
    let rel = if cfg!(windows) {
        PathBuf::from("Scripts").join("python.exe")
    } else {
        PathBuf::from("bin").join("python")
    };
    let venv = root.join("venv").join(&rel);
    std::fs::create_dir_all(venv.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(&venv, "").unwrap();
    assert_eq!(venv_python_in(&root), Some(venv.to_string_lossy().into()));
    let dot_venv = root.join(".venv").join(&rel);
    std::fs::create_dir_all(dot_venv.parent().unwrap()).unwrap();
    std::fs::write(&dot_venv, "").unwrap();
    let dot_venv_str = dot_venv.to_string_lossy().into_owned();
    assert_eq!(
        venv_python_in(&root).as_deref(),
        Some(dot_venv_str.as_str())
    );

    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    app.editor.workspace = Some(winc_editor::Workspace::open(&root).unwrap());
    let mut sub_pyright = key("/bin/basedpyright-langserver", None);
    sub_pyright.root = sub;
    let expected_venv = python_json(&dot_venv_str);
    // 子包无 .venv 时回退到工作区根目录的 .venv。
    assert_eq!(
        app.lsp_settings_for(&sub_pyright).as_deref(),
        Some(expected_venv.as_str())
    );
    // 用户通过「选择 Python 解释器」指定解释器时优先使用，切回自动后恢复 .venv。
    app.choose_python(Some(PathBuf::from("/opt/conda/bin/python")));
    assert_eq!(
        app.lsp_settings_for(&sub_pyright).as_deref(),
        Some(r#"{"python":{"pythonPath":"/opt/conda/bin/python"}}"#)
    );
    app.choose_python(None);
    assert_eq!(
        app.lsp_settings_for(&sub_pyright).as_deref(),
        Some(expected_venv.as_str())
    );
    let _ = std::fs::remove_dir_all(&root);
}
