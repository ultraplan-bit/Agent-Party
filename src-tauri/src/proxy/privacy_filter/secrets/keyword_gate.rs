use super::SecretRule;
use aho_corasick::{AhoCorasick, MatchKind};

/// 关键词预筛，语义与「`text.to_lowercase()` 后逐条 `contains(keyword)`」完全一致。
///
/// ASCII 关键词直接扫描原文；只有会小写展开到 ASCII 的 K / İ 或非 ASCII 关键词
/// 才需要 Unicode 小写副本。中文对话不因此分配整块副本。
pub(super) struct KeywordGate {
    /// 由全部规则的关键词（小写、去重）构建的自动机；构建失败时为 None，退回逐条 contains
    automaton: Option<AhoCorasick>,
    ascii_keywords: bool,
    /// 自动机里第 i 个关键词 → 带这个关键词的规则下标
    keyword_rules: Vec<Vec<usize>>,
    /// 没有关键词（或含空关键词）的规则，始终参与
    always_active: Vec<usize>,
}

impl KeywordGate {
    #[cfg(test)]
    pub(super) fn disable_automaton(&mut self) {
        self.automaton = None;
    }

    pub(super) fn build(rules: &[SecretRule]) -> Self {
        let mut keywords: Vec<String> = Vec::new();
        let mut keyword_rules: Vec<Vec<usize>> = Vec::new();
        let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut always_active = Vec::new();
        for (rule_idx, rule) in rules.iter().enumerate() {
            // 旧实现：keywords 为空 → 总是参与；`low.contains("")` 恒为真 → 同样总是参与
            if rule.keywords.is_empty() || rule.keywords.iter().any(String::is_empty) {
                always_active.push(rule_idx);
                continue;
            }
            for keyword in &rule.keywords {
                let id = *index.entry(keyword.as_str()).or_insert_with(|| {
                    keywords.push(keyword.clone());
                    keyword_rules.push(Vec::new());
                    keywords.len() - 1
                });
                if keyword_rules[id].last() != Some(&rule_idx) {
                    keyword_rules[id].push(rule_idx);
                }
            }
        }
        let automaton = if keywords.is_empty() {
            None
        } else {
            match AhoCorasick::builder()
                .match_kind(MatchKind::Standard)
                .ascii_case_insensitive(true)
                .build(&keywords)
            {
                Ok(ac) => Some(ac),
                Err(e) => {
                    log::warn!("[PrivacyFilter] Keyword automaton build failed, falling back: {e}");
                    None
                }
            }
        };
        Self {
            ascii_keywords: keywords.iter().all(|keyword| keyword.is_ascii()),
            automaton,
            keyword_rules,
            always_active,
        }
    }

    /// 返回每条规则是否需要跑正则
    pub(super) fn active_rules(&self, rules: &[SecretRule], text: &str) -> Vec<bool> {
        /// 标记规则为活跃，返回是否所有规则都已活跃
        fn mark(active: &mut [bool], remaining: &mut usize, i: usize) -> bool {
            if !active[i] {
                active[i] = true;
                *remaining -= 1;
            }
            *remaining == 0
        }

        let mut active = vec![false; rules.len()];
        let mut remaining = rules.len();
        for &i in &self.always_active {
            mark(&mut active, &mut remaining, i);
        }
        if remaining == 0 {
            return active;
        }
        let Some(ac) = &self.automaton else {
            // 自动机不可用：原样执行旧逻辑
            let low = text.to_lowercase();
            for (i, rule) in rules.iter().enumerate() {
                if rule.keywords.iter().any(|k| low.contains(k.as_str())) {
                    mark(&mut active, &mut remaining, i);
                }
            }
            return active;
        };
        let lowered;
        let haystack = if self.ascii_keywords && !text.contains(['K', 'İ']) {
            text
        } else {
            lowered = text.to_lowercase();
            lowered.as_str()
        };
        // Standard 语义下 overlapping 迭代报告每一处出现，互相包含的关键词也不会漏
        'scan: for m in ac.find_overlapping_iter(haystack) {
            for &i in &self.keyword_rules[m.pattern().as_usize()] {
                if mark(&mut active, &mut remaining, i) {
                    break 'scan;
                }
            }
        }
        active
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ascii_lowercase_expansions_use_the_unicode_fallback() {
        for c in (128..=0x10ffff).filter_map(char::from_u32) {
            if c.to_lowercase().any(|lower| lower.is_ascii()) {
                assert!(matches!(c, 'K' | 'İ'), "new ASCII expansion: {c}");
            }
        }
    }
}
