//! 【Git】【工作区比较】读取指定版本与工作区的差异。

use super::*;

impl Git {
    /// 返回版本 `rev` 与当前工作区之间改动的文件及各文件的增删行数，按路径排序。
    ///
    /// # Errors
    ///
    /// `git` 运行失败、超时或被取消时返回原因。
    pub fn worktree_diff_files(
        &self,
        root: &Path,
        rev: &str,
        cancel: &Cancel,
    ) -> Result<Vec<CommitFile>, String> {
        let mut command = self.command(root);
        command.args([
            "diff",
            "-M",
            "-l200",
            "-z",
            "--raw",
            "--numstat",
            // 不进入子模块：其配置不在信任检查的范围内。
            "--ignore-submodules=dirty",
            "--end-of-options",
            rev,
            "--",
        ]);
        let stdout = self.run(&mut command, SHOW_TIMEOUT, cancel)?;
        let mut files = parse_diff_tree(&stdout, root);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }
}
