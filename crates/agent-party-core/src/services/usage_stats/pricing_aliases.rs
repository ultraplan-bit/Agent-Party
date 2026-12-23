//! Agent 和 API 模型标识的计价候选与归一规则。

use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PricingCandidate {
    pub(super) model_id: String,
    pub(super) allow_prefix_match: bool,
}

pub(super) fn is_placeholder_pricing_model(model_id: &str) -> bool {
    let normalized = model_id.trim().to_ascii_lowercase();
    normalized.is_empty() || matches!(normalized.as_str(), "unknown" | "null" | "none")
}

pub(super) fn model_pricing_candidates(model_id: &str) -> Vec<PricingCandidate> {
    let cleaned = clean_model_id_for_pricing(model_id);
    if is_placeholder_pricing_model(&cleaned) {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    let mut queue = VecDeque::from([PricingCandidate {
        model_id: cleaned,
        allow_prefix_match: true,
    }]);
    if let Some(joined) = rejoin_vendor_shorthand(model_id) {
        queue.push_back(PricingCandidate {
            model_id: joined,
            allow_prefix_match: false,
        });
    }

    while let Some(candidate) = queue.pop_front() {
        let allow_prefix_match = candidate.allow_prefix_match;
        if !push_unique_candidate(&mut candidates, candidate.clone()) {
            continue;
        }
        let candidate = candidate.model_id;
        let push_derived = |queue: &mut VecDeque<PricingCandidate>, model_id: String| {
            queue.push_back(PricingCandidate {
                model_id,
                allow_prefix_match,
            });
        };

        if let Some(stripped) = strip_known_model_namespace(&candidate) {
            push_derived(&mut queue, stripped);
        }
        if let Some(stripped) = strip_claude_desktop_non_anthropic_prefix(&candidate) {
            push_derived(&mut queue, stripped);
        }
        if let Some(stripped) = strip_bedrock_model_version_suffix(&candidate) {
            push_derived(&mut queue, stripped);
        }
        if candidate.starts_with("claude-")
            && candidate.contains('.')
            && strip_claude_desktop_non_anthropic_prefix(&candidate).is_none()
        {
            push_derived(&mut queue, candidate.replace('.', "-"));
        }
        if let Some(stripped) = strip_model_date_suffix(&candidate) {
            push_derived(&mut queue, stripped);
        }
        if let Some(stripped) = strip_reasoning_effort_suffix(&candidate) {
            push_derived(&mut queue, stripped);
        }
        if let Some(dotted) = fireworks_version_dots(&candidate) {
            queue.push_back(PricingCandidate {
                model_id: dotted,
                allow_prefix_match: false,
            });
        }
        if candidate == "gemini-helium-tiered" {
            queue.push_back(PricingCandidate {
                model_id: "gemini-helium".to_string(),
                allow_prefix_match: false,
            });
        }
        // AGY's built-in subagents (such as browser) and native generations report
        // Gemini Flash thinking-level endpoints as `gemini-<ver>-flash-tiered`.
        // Keep the raw ID and any exact custom price; otherwise fall back only to an
        // exact `gemini-<ver>-flash` row so missing base Flash models never prefix-match
        // sibling `gemini-<ver>-flash-lite` or custom sub-tier entries.
        if let Some(stripped) = strip_gemini_flash_tiered_suffix(&candidate) {
            queue.push_back(PricingCandidate {
                model_id: stripped,
                allow_prefix_match: false,
            });
        }
        // AGY records some Hydrogen generations as `gemini-4-hydrogen-tiered[-<effort>]`.
        // FIFO keeps exact variant prices ahead of this exact-only base estimate.
        if candidate == "gemini-4-hydrogen-tiered" {
            queue.push_back(PricingCandidate {
                model_id: "gemini-4-hydrogen".to_string(),
                allow_prefix_match: false,
            });
        }
        // AGY's "Gemini 4 Hydrogen (Orchestrator)" and per-step worker alias
        // `gemini-flash-worker-agy` are the same Hydrogen worker.
        // Keep the raw ID and any exact custom price; otherwise fall back only to an
        // exact `gemini-4-hydrogen` row.
        if matches!(
            candidate.as_str(),
            "gemini-4-hydrogen-orchestrator" | "gemini-flash-worker-agy"
        ) {
            queue.push_back(PricingCandidate {
                model_id: "gemini-4-hydrogen".to_string(),
                allow_prefix_match: false,
            });
        }
        // AGY records "Claude Opus 4.6 (Thinking)" as `claude-opus-4.6-thinking`. Extended
        // thinking is billed at the model's own rates, so price it exactly like the base
        // Claude ID, including the usual short-ID-to-dated-row match (Sonnet 4.5 only has a
        // dated row). Only Claude: other `-thinking` IDs (such as `kimi-k2-thinking`) are
        // separately priced models.
        if let Some(stripped) = strip_claude_thinking_suffix(&candidate) {
            push_derived(&mut queue, stripped);
        }
    }

    candidates
}

pub(super) fn clean_model_id_for_pricing(model_id: &str) -> String {
    let normalized = model_id
        .rsplit_once('/')
        .map_or(model_id, |(_, r)| r)
        .split(':')
        .next()
        .unwrap_or(model_id)
        .trim()
        .replace('@', "-")
        .to_ascii_lowercase();

    normalized
        .trim_end_matches(crate::claude_desktop_config::ONE_M_CONTEXT_MARKER)
        .trim()
        .to_string()
}

fn push_unique_candidate(
    candidates: &mut Vec<PricingCandidate>,
    candidate: PricingCandidate,
) -> bool {
    if candidate.model_id.is_empty() {
        return false;
    }
    if let Some(existing) = candidates
        .iter_mut()
        .find(|existing| existing.model_id == candidate.model_id)
    {
        if !existing.allow_prefix_match && candidate.allow_prefix_match {
            existing.allow_prefix_match = true;
            return true;
        }
        return false;
    }
    candidates.push(candidate);
    true
}

pub(super) fn strip_known_model_namespace(model_id: &str) -> Option<String> {
    if let Some(pos) = model_id.rfind("claude-") {
        if pos > 0 {
            return Some(model_id[pos..].to_string());
        }
    }

    for marker in [
        "openai.",
        "anthropic.",
        "google.",
        "moonshot.",
        "moonshotai.",
        "bedrock.",
        "global.",
    ] {
        if let Some(stripped) = model_id.strip_prefix(marker) {
            return Some(stripped.to_string());
        }
    }

    None
}

pub(super) fn strip_claude_desktop_non_anthropic_prefix(model_id: &str) -> Option<String> {
    const NON_ANTHROPIC_MARKERS: &[&str] = &[
        "abab",
        "ark-code",
        "arctic",
        "astron",
        "codex",
        "command-r",
        "deepseek",
        "doubao",
        "ernie",
        "gemini",
        "gemma",
        "glm",
        "gpt",
        "grok",
        "hermes",
        "hy3",
        "hunyuan",
        "jamba",
        "kimi",
        "lfm",
        "llama",
        "longcat",
        "mercury",
        "mimo",
        "minimax",
        "mistral",
        "mixtral",
        "moonshot",
        "nemotron",
        "nova-",
        "openai",
        "qianfan",
        "qwen",
        "seed-",
        "solar",
        "stepfun",
    ];

    let rest = model_id.strip_prefix("claude-")?;
    NON_ANTHROPIC_MARKERS
        .iter()
        .any(|marker| rest.starts_with(marker))
        .then(|| rest.to_string())
}

pub(super) fn strip_bedrock_model_version_suffix(model_id: &str) -> Option<String> {
    let (base, suffix) = model_id.rsplit_once("-v")?;
    (!base.is_empty() && !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .then(|| base.to_string())
}

pub(super) fn strip_model_date_suffix(model_id: &str) -> Option<String> {
    let bytes = model_id.as_bytes();
    if bytes.len() > 11 {
        let start = bytes.len() - 11;
        let suffix = &bytes[start..];
        let is_iso_date = suffix[0] == b'-'
            && suffix[1..5].iter().all(|b| b.is_ascii_digit())
            && suffix[5] == b'-'
            && suffix[6..8].iter().all(|b| b.is_ascii_digit())
            && suffix[8] == b'-'
            && suffix[9..11].iter().all(|b| b.is_ascii_digit());
        if is_iso_date {
            return Some(model_id[..start].to_string());
        }
    }

    let (base, suffix) = model_id.rsplit_once('-')?;
    if base.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // 8 位 YYYYMMDD（如 -20250615；OpenAI / Claude / 通义千问等）。
    if suffix.len() == 8 {
        return Some(base.to_string());
    }
    // 6 位 YYMMDD（如 -260628；火山方舟 doubao-seed-*、部分国产厂商）。
    // 6 位比 8 位更易误伤非日期尾巴（如 -123456 的版本号），故额外校验
    // 月 01-12、日 01-31 才剥离；剥不动时退回 None 由上层精确匹配兜底。
    if suffix.len() == 6 {
        let month: u32 = suffix[2..4].parse().unwrap_or(0);
        let day: u32 = suffix[4..6].parse().unwrap_or(0);
        if (1..=12).contains(&month) && (1..=31).contains(&day) {
            return Some(base.to_string());
        }
    }
    None
}

pub(super) const REASONING_EFFORT_SUFFIXES: &[&str] =
    &["-minimal", "-low", "-medium", "-high", "-xhigh"];

fn strip_ascii_case_insensitive_suffix<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() <= suffix.len() {
        return None;
    }
    let split = s.len() - suffix.len();
    if !s.is_char_boundary(split) {
        return None;
    }
    s[split..]
        .eq_ignore_ascii_case(suffix)
        .then_some(&s[..split])
}

fn strip_reasoning_effort_suffix(model_id: &str) -> Option<String> {
    for suffix in REASONING_EFFORT_SUFFIXES {
        if let Some(stripped) = strip_ascii_case_insensitive_suffix(model_id, suffix) {
            return Some(stripped.to_string());
        }
    }
    None
}

pub(super) fn strip_statistics_tiered_suffix(model_id: &str) -> Option<&str> {
    let stripped = strip_ascii_case_insensitive_suffix(model_id, "-tiered")?;
    let tail = model_id.rsplit_once('/').map_or(model_id, |(_, r)| r);
    let lower_tail = tail.to_ascii_lowercase();
    let normalized_tail = strip_known_model_namespace(&lower_tail).unwrap_or(lower_tail);
    let is_known_tiered = matches!(
        normalized_tail.as_str(),
        "gemini-4-hydrogen-tiered" | "gemini-helium-tiered"
    ) || strip_gemini_flash_tiered_suffix(&normalized_tail).is_some();
    is_known_tiered.then_some(stripped)
}

pub(super) fn reasoning_tier_merge_targets(model_id: &str) -> Vec<&str> {
    let mut targets = Vec::new();
    let after_effort = REASONING_EFFORT_SUFFIXES
        .iter()
        .find_map(|suffix| strip_ascii_case_insensitive_suffix(model_id, suffix));
    if let Some(base_after_effort) = after_effort {
        if let Some(base_after_tiered) = strip_statistics_tiered_suffix(base_after_effort) {
            targets.push(base_after_tiered);
        }
        targets.push(base_after_effort);
    } else if let Some(base_after_tiered) = strip_statistics_tiered_suffix(model_id) {
        targets.push(base_after_tiered);
    }
    targets
}

const VENDOR_SHORTHAND_NAMESPACES: &[&str] = &["minimax"];

fn rejoin_vendor_shorthand(model_id: &str) -> Option<String> {
    let (namespace, rest) = model_id.trim().rsplit_once('/')?;
    let vendor = namespace.rsplit('/').next()?.trim().to_ascii_lowercase();
    if !VENDOR_SHORTHAND_NAMESPACES.contains(&vendor.as_str()) {
        return None;
    }
    let rest = rest.trim();
    if rest.is_empty() || rest.to_ascii_lowercase().starts_with(&vendor) {
        return None;
    }
    Some(clean_model_id_for_pricing(&format!("{vendor}-{rest}")))
}

/// `glm-5p3` -> `glm-5.3`: replaces each `p` sitting between two digits.
fn fireworks_version_dots(model_id: &str) -> Option<String> {
    let bytes = model_id.as_bytes();
    let mut changed = false;
    let dotted: String = model_id
        .char_indices()
        .map(|(i, ch)| {
            let is_version_dot = ch == 'p'
                && i > 0
                && bytes[i - 1].is_ascii_digit()
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit);
            if is_version_dot {
                changed = true;
                '.'
            } else {
                ch
            }
        })
        .collect();
    changed.then_some(dotted)
}

fn strip_gemini_flash_tiered_suffix(model_id: &str) -> Option<String> {
    let version = model_id
        .strip_prefix("gemini-")?
        .strip_suffix("-flash-tiered")?;
    (!version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
    .then(|| format!("gemini-{version}-flash"))
}

pub(super) fn strip_claude_thinking_suffix(model_id: &str) -> Option<String> {
    if !model_id.starts_with("claude-")
        || strip_claude_desktop_non_anthropic_prefix(model_id).is_some()
    {
        return None;
    }
    let base = model_id.strip_suffix("-thinking")?;
    (base.len() > "claude-".len()).then(|| base.to_string())
}

pub(super) fn should_try_pricing_prefix_match(model_id: &str) -> bool {
    if matches!(
        model_id,
        "gemini-4-hydrogen-tiered"
            | "gemini-4-hydrogen-orchestrator"
            | "gemini-flash-worker-agy"
            | "gemini-helium-tiered"
    ) || strip_gemini_flash_tiered_suffix(model_id).is_some()
    {
        return false;
    }

    let dash_count = model_id.matches('-').count();

    if model_id.starts_with("claude-") {
        return dash_count >= 3;
    }

    if ["o1", "o3", "o4", "o5"]
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
    {
        return dash_count >= 1;
    }

    const PREFIX_MATCH_FAMILIES: &[&str] = &[
        "gpt-",
        "gemini-",
        "deepseek-",
        "qwen-",
        "glm-",
        "kimi-",
        "minimax-",
    ];

    PREFIX_MATCH_FAMILIES
        .iter()
        .any(|prefix| model_id.starts_with(prefix))
        && dash_count >= 2
}
