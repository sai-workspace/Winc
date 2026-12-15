//! 【Jev】【路由明细】读取内核输出的预选报告，以原始分组为准，避免按舍入后的概率重复判断。

pub(super) struct Report<'a> {
    pub counts: &'a str,
    pub threshold: &'a str,
    pub elapsed: &'a str,
    pub hits: usize,
    pub items: Vec<Item<'a>>,
}

pub(super) struct Item<'a> {
    pub kind: &'a str,
    pub name: &'a str,
    pub probability: f32,
}

/// 【Jev】【路由明细】从 output 提取完整报告，缺项、格式变化或历史回放时返回空值以显示原文。
pub(super) fn parse(output: &str) -> Option<Report<'_>> {
    // 1. 解析统计信息与内核给出的命中数
    let mut lines = output.lines();
    let mut fields = lines
        .next()?
        .strip_prefix("阶段: 回合前导预选 | ")?
        .split('|')
        .map(str::trim);
    let counts = fields.next()?.strip_prefix("候选: ")?;
    let threshold = fields.next()?.strip_prefix("阈值: ")?;
    let elapsed = fields.next()?.strip_prefix("耗时: ")?;
    if fields.next().is_some() {
        return None;
    }
    let hits = match lines.next()? {
        "命中结果: 无达标候选" => 0,
        line => line
            .strip_prefix("命中结果 (")?
            .strip_suffix(" 项):")?
            .parse()
            .ok()?,
    };
    // 2. 未达标候选可与最后一个命中项同分，保留服务端排序与分界
    let mut items = Vec::new();
    let mut misses = false;
    for line in lines {
        if line == "未达标参考（按概率降序）:" && !misses && items.len() == hits {
            misses = true;
            continue;
        }
        let (kind, detail) = line.trim().strip_prefix('[')?.split_once("] ")?;
        let (name, score) = detail.rsplit_once("  p=")?;
        let probability = score.parse().ok()?;
        if !(0.0..=1.0).contains(&probability)
            || name.is_empty()
            || !matches!(kind, "工具" | "技能" | "记忆")
        {
            return None;
        }
        items.push(Item {
            kind,
            name,
            probability,
        });
    }
    if items.len() < hits || misses != (items.len() > hits) {
        return None;
    }
    Some(Report {
        counts,
        threshold,
        elapsed,
        hits,
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【Jev】【路由明细】无参数，验证零命中、临界分数和不完整报告，无返回值。
    #[test]
    fn respects_group_boundary_and_falls_back_on_unknown_data() {
        let head =
            "阶段: 回合前导预选 | 候选: 2（工具 2 / 技能 0 / 记忆 0）| 阈值: 0.50 | 耗时: 12ms";
        let empty = format!("{head}\n命中结果: 无达标候选");
        assert!(parse(&empty).unwrap().items.is_empty());
        let data = format!(
            "{head}\n命中结果 (1 项):\n  [工具] a  p=0.50\n未达标参考（按概率降序）:\n  [工具] b  p=0.50"
        );
        let report = parse(&data).unwrap();
        assert_eq!(report.hits, 1);
        assert_eq!(report.items[1].name, "b");
        assert!(parse(&data.replace("0.50", "NaN")).is_none());
        assert!(parse(&format!("{data}\n更多详情")).is_none());
        assert!(parse("阶段: 回合前导预选（历史回放）").is_none());
    }
}
