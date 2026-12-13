//! 【Winc Agent】【档案编辑】校验用户输入，避免跨 Bot 覆盖或静默扩大授权。

use super::*;
use std::path::PathBuf;

impl PersonalHubModalState {
    /// 【Winc Agent】【表单校验】接收当前草稿并只改 cfg 的目标字段，返回校验结果。
    fn apply_fields(&self, cfg: &mut BotConfig) -> Result<(), String> {
        let page = &self.profile;
        let first = page.first.text().trim();
        let second = page.second.text().trim();
        let line = |text: &str, limit: usize| {
            !text.contains(['<', '>'])
                && !text.chars().any(char::is_control)
                && text.chars().count() <= limit
        };
        if [first, second]
            .iter()
            .any(|s| self.scheduler.secrets.redact_output(s) != *s)
        {
            return Err("请移除凭据后再保存".into());
        }
        match page.section {
            Section::Identity => {
                if first.is_empty() || !line(first, 64) || !line(second, 256) {
                    return Err("请填写名称（最多 64 字）及单行职责（最多 256 字）".into());
                }
                cfg.name = first.into();
                cfg.description = second.into();
            }
            Section::Model => {
                if !line(first, 256) || first.contains(char::is_whitespace) {
                    return Err("模型标识不能含空白或标签".into());
                }
                cfg.model = (!first.is_empty()).then(|| first.to_owned());
            }
            Section::Projects => {
                let mut folders = Vec::new();
                for line in first.lines().map(str::trim).filter(|s| !s.is_empty()) {
                    let path = PathBuf::from(line);
                    if !path.is_absolute() || !path.is_dir() {
                        return Err(format!("需要已存在的绝对目录路径  {line}"));
                    }
                    let path = path.canonicalize().map_err(|e| e.to_string())?;
                    if !folders.contains(&path) {
                        folders.push(path)
                    }
                }
                cfg.workspaces = folders;
            }
            Section::Computer => {
                cfg.max_concurrent_workers = first
                    .parse()
                    .ok()
                    .filter(|n| (1..=64).contains(n))
                    .ok_or("并行任务上限需为 1 至 64")?;
                cfg.max_daily_worker_spawns = second
                    .parse()
                    .ok()
                    .filter(|n| (1..=10000).contains(n))
                    .ok_or("每日派发上限需为 1 至 10000")?;
            }
            Section::Upkeep => {
                cfg.memory_upkeep.hour_utc = first
                    .parse()
                    .ok()
                    .filter(|&n| n < 24)
                    .ok_or("整理时间需为 0 至 23 整点")?;
                cfg.look_around.interval_hours = second
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("巡检间隔需为 1 至 255 小时")?;
            }
            Section::Ask | Section::Tools => {
                let tools = page.section == Section::Tools;
                let mut names = Vec::<String>::new();
                for name in first
                    .split([',', '，', '\n'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if !line(name, 256)
                        || name.contains(['*', ' '])
                        || (tools
                            && !name.chars().all(|c| {
                                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
                            }))
                    {
                        return Err("请逐项输入准确标识，不支持通配符或空格".into());
                    }
                    if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                        names.push(name.into())
                    }
                }
                if tools {
                    cfg.coordinator_self_deny = names
                } else {
                    cfg.who_can_ask = names;
                    if cfg.who_can_ask.is_empty() {
                        cfg.preferences.sharing_paused = false
                    }
                }
            }
            _ => return Err("该设置不可编辑".into()),
        }
        Ok(())
    }

    /// 【Winc Agent】【保存档案】以 cfg 的版本保存当前表单，成功后返回上层，返回是否已保存。
    pub(super) fn save_profile(&mut self, mut cfg: BotConfig) -> bool {
        let page = &self.profile;
        let section = page.section;
        if let Some(note) = page.note() {
            match self.scheduler.bots.save_owner_note(
                &cfg.id,
                note,
                page.original.clone(),
                page.first.text().into(),
                &self.scheduler.secrets,
            ) {
                Err(e) => {
                    self.status_note = Some((e.to_string(), true));
                    return false;
                }
                Ok(_) => {
                    self.refresh();
                    self.refresh_profile();
                }
            }
        } else {
            if let Err(e) = self.apply_fields(&mut cfg) {
                self.status_note = Some((e, true));
                return false;
            }
            if !self.persist(cfg) {
                return false;
            }
        }
        self.profile_back();
        self.status_note = Some((
            if matches!(section, Section::Model | Section::Projects) {
                "已保存，重新启动此 Bot 后使用新的启动配置"
            } else {
                "已保存"
            }
            .into(),
            false,
        ));
        true
    }

    /// 【Winc Agent】【归档确认】检查停用状态及手输标识，传入 cfg，返回是否已移出列表。
    pub(super) fn archive_profile(&mut self, cfg: BotConfig) -> bool {
        if self.profile.section != Section::Archive || self.profile.first.text().trim() != cfg.id {
            self.status_note = Some(("请输入完整的 Bot ID".into(), true));
            return false;
        }
        if cfg.enabled
            || self.runtime_pending()
            || self.runtime_by_bot.get(&cfg.id).is_some_and(|r| r.online)
        {
            self.status_note = Some(("请先停止运行并停用 Bot".into(), true));
            return false;
        }
        match self.scheduler.bots.archive_bot(&cfg) {
            Ok(path) => {
                self.reset_page();
                self.refresh();
                self.status_note = Some((format!("已归档至 {}", path.display()), false));
                true
            }
            Err(e) => {
                self.status_note = Some((e.to_string(), true));
                false
            }
        }
    }
}
