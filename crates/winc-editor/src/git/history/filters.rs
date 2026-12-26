//! 【版本控制】【历史查询】构造提交筛选条件和版本范围。

use super::*;

/// 追加日志按说明、作者和日期筛选的选项。
pub(super) fn add_filters(command: &mut Command, query: &LogQuery) {
    let text = query.text.trim();
    if query.skips_commits() {
        command.args(["--regexp-ignore-case", "--fixed-strings"]);
    }
    if !text.is_empty() {
        command.arg(format!("--grep={text}"));
    }
    // 几个 `--author` 之间是「或」：任一作者的提交都列出。作者按 `.mailmap` 映射后的身份匹配，
    // 与列表中显示的一致（`LOG_FORMAT`）。
    command.arg("--use-mailmap");
    for author in &query.authors {
        command.arg(format!("--author={author}"));
    }
    if let Some(days) = query.since_days {
        command.arg(format!("--since={days}.days.ago"));
    }
    if query.first_parent {
        command.arg("--first-parent");
    }
}

/// 所有本地分支、远程分支、标签与游离的 HEAD；允许仓库还没有提交。
pub(super) const ALL_REVISIONS: [&str; 5] = [
    "--ignore-missing",
    "--branches",
    "--remotes",
    "--tags",
    "HEAD",
];

/// 追加日志从哪些提交往回查找；其后只能是 `--` 和路径。
///
/// 分支名前面加 `--end-of-options`：叫 `-x` 的分支不会被当成选项。
pub(super) fn add_revisions(command: &mut Command, query: &LogQuery) {
    match (query.branches.as_slice(), query.branch_scope, &query.path) {
        ([], BranchScope::All, Some(_)) => {
            command.arg("HEAD");
        }
        ([], BranchScope::All, None) => {
            command.args(ALL_REVISIONS);
        }
        ([], BranchScope::Local, _) => {
            command.arg("--branches");
        }
        ([], BranchScope::Remote, _) => {
            command.arg("--remotes");
        }
        (branches, _, _) => {
            command
                .args(["--ignore-missing", "--end-of-options"])
                .args(branches);
        }
    }
}
