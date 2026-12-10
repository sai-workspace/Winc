//! 【Winc Agent】【工作区外 `@` 文件过滤与选取专项测试】覆盖：
//! 1. Windows 盘符（`C:\` / `D:/` / `C:`）、UNC 安全门禁（`\\server\share\`）、Unix 绝对路径、
//!    `~/`、`../` 与带空格引号 `@"..."` 触发识别，且对常规工作区查询零拦截；
//! 2. 严格单层浅目录扫描（绝不递归子目录）、条目上限/取消令牌保护、16 目录 LRU 与负缓存防刷盘；
//! 3. 目录候选 Tab/Enter 逐级钻入（含空格路径自动补 `@"`）、最终选中文件闭合引号与原子登记及浮窗离屏绘制。

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use winc_agent::{ExternalDirEntry, ExternalDirScanResult, scan_external_dir_shallow};

use super::*;
use crate::app::agent::external_completion::{
    EXTERNAL_DIR_BADGE, EXTERNAL_FILE_BADGE, ExternalPathCompletionCache,
    detect_external_at_trigger, is_directory_completion_item, is_external_completion_menu,
};

#[test]
fn external_at_trigger_parses_windows_unix_home_parent_quoted_and_guards_unc() {
    let cwd = "/home/user/proj/Winc";

    // 1. Windows 盘符根与嵌套路径（含正反斜杠）
    let q = detect_external_at_trigger("看看 @C:\\", cwd).expect("应识别 @C:\\");
    assert_eq!(q.display_prefix, "C:\\");
    assert_eq!(q.filter, "");
    assert_eq!(q.sep, '\\');
    assert!(!q.quoted);

    let q2 = detect_external_at_trigger("@C:\\Users\\sn", cwd).expect("应识别 @C:\\Users\\sn");
    assert_eq!(q2.display_prefix, "C:\\Users\\");
    assert_eq!(q2.filter, "sn");
    assert_eq!(q2.sep, '\\');

    let q3 = detect_external_at_trigger("@D:/Code/app", cwd).expect("应识别 @D:/Code/app");
    assert_eq!(q3.display_prefix, "D:/Code/");
    assert_eq!(q3.filter, "app");
    assert_eq!(q3.sep, '/');

    let q4 = detect_external_at_trigger("@C:", cwd).expect("应识别盘符根 @C:");
    assert_eq!(q4.display_prefix, "C:\\");
    assert_eq!(q4.filter, "");

    // 2. 带空格引号路径（未闭合态允许空格继续过滤）
    let q5 = detect_external_at_trigger("打开 @\"C:\\Program Files\\Git\\b", cwd)
        .expect("应识别未闭合带空格引号路径");
    assert!(q5.quoted);
    assert_eq!(q5.display_prefix, "C:\\Program Files\\Git\\");
    assert_eq!(q5.filter, "b");
    assert!(detect_external_at_trigger("@\"C:\\Program Files\\a.txt\"", cwd).is_none());

    // 3. Windows UNC 安全门禁：未输满 \\server\share\ 时绝不触发网络扫描
    assert!(detect_external_at_trigger("@\\\\", cwd).is_none());
    assert!(detect_external_at_trigger("@\\\\fileserver", cwd).is_none());
    assert!(detect_external_at_trigger("@\\\\fileserver\\share", cwd).is_none());
    let unc = detect_external_at_trigger("@\\\\fileserver\\share\\doc", cwd)
        .expect("输入至 \\\\server\\share\\ 后应允许扫描");
    assert_eq!(unc.display_prefix, "\\\\fileserver\\share\\");
    assert_eq!(unc.filter, "doc");

    // 4. Unix 绝对路径与父级相对路径
    let u = detect_external_at_trigger("读取 @/etc/hos", cwd).expect("应识别 Unix 绝对路径");
    assert_eq!(u.display_prefix, "/etc/");
    assert_eq!(u.filter, "hos");

    let rel = detect_external_at_trigger("@../sai/sr", cwd).expect("应识别 ../ 外部相对路径");
    assert_eq!(rel.display_prefix, "../sai/");
    assert_eq!(rel.filter, "sr");
    assert_eq!(rel.dir_path, PathBuf::from("/home/user/proj/sai"));

    // 5. 常规工作区查询与邮箱绝不误触发外部路径引擎
    assert!(detect_external_at_trigger("@", cwd).is_none());
    assert!(detect_external_at_trigger("@main", cwd).is_none());
    assert!(detect_external_at_trigger("@src/app.rs", cwd).is_none());
    assert!(detect_external_at_trigger("user@example.com", cwd).is_none());
}

#[test]
fn external_completion_drills_into_spaced_dirs_picks_file_and_stays_shallow() {
    let base = std::env::temp_dir().join(format!(
        "winc_ext_comp_e2e_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let ws = base.join("workspace");
    let ext = base.join("external_pool");
    let spaced = ext.join("My Docs");
    let deep = spaced.join("nested_sub");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(ws.join("inside.rs"), "fn main() {}\n").unwrap();
    std::fs::write(ext.join("alpha.toml"), "k = 1\n").unwrap();
    std::fs::write(ext.join(".hidden_cfg"), "secret\n").unwrap();
    std::fs::write(spaced.join("report.txt"), "hello\n").unwrap();
    std::fs::write(deep.join("deep_secret.rs"), "should not appear in shallow root\n").unwrap();

    let mut app = app_with(&ws, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();

    // 1. 输入外部绝对路径 `@<ext>/`：仅列出直接子项，绝不递归拉出孙级 `deep_secret.rs`
    let ext_prefix = format!("@{}/", ext.to_string_lossy().replace('\\', "/"));
    app.agent.composer.set_text(&ext_prefix);
    app.agent.composer.set_caret(ext_prefix.len(), false);
    app.refresh_agent_completion();
    paint(&mut app);

    let menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("输入工作区外目录前缀应弹出外部文件补全菜单");
    assert!(is_external_completion_menu(menu));
    let labels: Vec<&str> = menu.items.iter().map(|i| i.label.as_str()).collect();
    assert!(labels.contains(&"@My Docs/"), "应列出含空格直接子目录：{labels:?}");
    assert!(labels.contains(&"@alpha.toml"), "应列出直接子文件：{labels:?}");
    assert!(
        !labels.iter().any(|l| l.contains("deep_secret")),
        "单层浅扫描严禁递归列出深层孙文件：{labels:?}"
    );
    // 非隐藏目录排在文件与点文件之前
    assert_eq!(labels[0], "@My Docs/");
    assert!(is_directory_completion_item(&menu.items[0]));

    // 2. 在同目录继续键入过滤词 `My`：命中缓存过滤，选中目录后自动以 `@"...` 钻入不收起浮窗
    let filtered = format!("{ext_prefix}My");
    app.agent.composer.set_text(&filtered);
    app.agent.composer.set_caret(filtered.len(), false);
    app.refresh_agent_completion();
    assert_eq!(
        app.agent.completion_menu.as_ref().unwrap().items[0].badge,
        Some(EXTERNAL_DIR_BADGE)
    );
    app.accept_agent_completion();
    let after_dir = app.agent.composer.text().to_owned();
    assert!(
        after_dir.starts_with("@\"") && after_dir.ends_with("My Docs/"),
        "采纳含空格外部目录应自动开启引号且不加尾随空格以继续钻入：{after_dir:?}"
    );
    assert!(
        app.agent.composer_committed_atoms.is_empty(),
        "目录钻入阶段不应提前登记为最终文件原子"
    );
    let inner_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("采纳外部目录后应无缝刷新并保持打开下级目录补全菜单");
    assert!(
        inner_menu.items.iter().any(|i| i.label == "@report.txt"),
        "钻入 My Docs 后应立刻看到 report.txt"
    );

    // 3. 继续过滤并采纳最终文件 `report.txt`：闭合引号、补尾随空格、登记原子令牌并收起菜单
    let with_file_query = format!("{after_dir}rep");
    app.agent.composer.set_text(&with_file_query);
    app.agent.composer.set_caret(with_file_query.len(), false);
    app.refresh_agent_completion();
    let file_item = &app.agent.completion_menu.as_ref().unwrap().items[0];
    assert_eq!(file_item.badge, Some(EXTERNAL_FILE_BADGE));
    assert_eq!(file_item.label, "@report.txt");
    app.accept_agent_completion();
    let final_text = app.agent.composer.text().to_owned();
    assert!(
        final_text.starts_with("@\"") && final_text.ends_with("My Docs/report.txt\" "),
        "采纳含空格外部文件应闭合引号并附带尾随空格：{final_text:?}"
    );
    assert!(app.agent.completion_menu.is_none());
    assert_eq!(app.agent.composer_committed_atoms.len(), 1);

    // 4. 测试 `@../` 相对路径跳出工作区选取兄弟目录
    let rel_text = "@../ext".to_owned();
    app.agent.composer.set_text(&rel_text);
    app.agent.composer.set_caret(rel_text.len(), false);
    app.refresh_agent_completion();
    let rel_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("@../ext 应匹配到工作区外的兄弟目录 external_pool/");
    assert_eq!(rel_menu.items[0].label, "@external_pool/");
    assert_eq!(rel_menu.items[0].insert_text, "@../external_pool/");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn external_completion_cache_enforces_lru_negative_cache_and_cancel_safety() {
    let mut cache = ExternalPathCompletionCache::default();
    let cwd = "/tmp/ws";

    // 1. 同目录多次打字仅发起一次后台扫描（在途防重入 + 缓存命中零复扫）
    let (m1, req1) = cache.build_menu_nonblocking(cwd, "@/fake_dir/").unwrap();
    assert!(m1.unwrap().loading);
    let r1 = req1.expect("首次冷查应返回单次扫描请求");

    let (_, req_dup) = cache.build_menu_nonblocking(cwd, "@/fake_dir/ab").unwrap();
    assert!(req_dup.is_none(), "同目录扫描在途期间严禁重复派发扫描");

    // 2. 收到空结果（不存在目录）后形成负缓存，后续键入不再触发磁盘扫描
    assert!(cache.apply_scan_result(ExternalDirScanResult {
        dir_key: r1.dir_key.clone(),
        generation: r1.generation,
        entries: Vec::new(),
        truncated: false,
    }));
    let (m2, req_neg) = cache.build_menu_nonblocking(cwd, "@/fake_dir/abc").unwrap();
    assert!(m2.is_none());
    assert!(req_neg.is_none(), "负缓存有效期内不应重复扫描不存在的目录");

    // 3. 连续写入超过 16 个目录时 LRU 严格将缓存条数封顶于 16
    for i in 0..24 {
        let key = format!("/ext_dir_{i:02}");
        let query = format!("@{key}/");
        let (_, req) = cache.build_menu_nonblocking(cwd, &query).unwrap();
        let req = req.unwrap();
        assert!(cache.apply_scan_result(ExternalDirScanResult {
            dir_key: req.dir_key,
            generation: req.generation,
            entries: vec![ExternalDirEntry {
                name: format!("file_{i}.txt"),
                is_dir: false,
            }],
            truncated: false,
        }));
    }
    assert!(
        cache.cached_dir_count() <= 16,
        "LRU 缓存目录上限必须严格 <= 16，当前为 {}",
        cache.cached_dir_count()
    );

    // 4. 取消令牌置 true 时单层扫描立即零 I/O 返回
    let cancelled = AtomicBool::new(true);
    let (entries, truncated) = scan_external_dir_shallow(std::path::Path::new("."), &cancelled);
    assert!(entries.is_empty());
    assert!(!truncated);
}
