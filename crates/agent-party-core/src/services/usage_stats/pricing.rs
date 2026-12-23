//! 模型价格查询、请求内价格快照和同价模型分组。

use super::pricing_aliases::{
    clean_model_id_for_pricing, is_placeholder_pricing_model, model_pricing_candidates,
    reasoning_tier_merge_targets, should_try_pricing_prefix_match,
    strip_bedrock_model_version_suffix, strip_claude_desktop_non_anthropic_prefix,
    strip_known_model_namespace, strip_model_date_suffix, strip_statistics_tiered_suffix,
    REASONING_EFFORT_SUFFIXES,
};
use crate::error::AppError;
use crate::proxy::usage::calculator::ModelPricing;
use rusqlite::{Connection, OptionalExtension};
use std::collections::{HashMap, VecDeque};

/// 仅合并四项 token 单价完全一致且基础模型本身有明确价格的推理档位；
/// 缺失基础定价、或任意一项存在自定义差价时保持独立。
pub(super) fn statistics_model_with(
    conn: &impl PricingLookup,
    model: &str,
) -> Result<String, AppError> {
    let targets = reasoning_tier_merge_targets(model);
    if targets.is_empty() {
        return Ok(model.to_string());
    }
    let parse = |row: (String, String, String, String)| {
        ModelPricing::from_strings(&row.0, &row.1, &row.2, &row.3).ok()
    };
    let Some(pricing) = lookup_model_pricing(conn, model)?.and_then(parse) else {
        return Ok(model.to_string());
    };
    for target in targets {
        if let Some(base_pricing) = find_direct_model_pricing_row(conn, target)?.and_then(parse) {
            if pricing.input_cost_per_million == base_pricing.input_cost_per_million
                && pricing.output_cost_per_million == base_pricing.output_cost_per_million
                && pricing.cache_read_cost_per_million == base_pricing.cache_read_cost_per_million
                && pricing.cache_creation_cost_per_million
                    == base_pricing.cache_creation_cost_per_million
            {
                return Ok(target.to_string());
            }
        }
    }
    Ok(model.to_string())
}

pub(super) fn merged_reasoning_suffixes_for_filter(
    conn: &impl PricingLookup,
    model: &str,
) -> Result<Vec<String>, AppError> {
    if statistics_model_with(conn, model)? != model {
        return Ok(Vec::new());
    }
    let mut candidate_suffixes: Vec<String> = REASONING_EFFORT_SUFFIXES
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let tiered_probe = format!("{model}-tiered");
    if strip_statistics_tiered_suffix(&tiered_probe).is_some() {
        candidate_suffixes.push("-tiered".to_string());
        for effort in REASONING_EFFORT_SUFFIXES {
            candidate_suffixes.push(format!("-tiered{effort}"));
        }
    }
    let mut matched = Vec::new();
    for suffix in candidate_suffixes {
        let variant = format!("{model}{suffix}");
        if statistics_model_with(conn, &variant)? == model {
            matched.push(suffix);
        }
    }
    Ok(matched)
}

pub(crate) fn find_model_pricing(conn: &Connection, model_id: &str) -> Option<ModelPricing> {
    find_model_pricing_row(conn, model_id)
        .ok()
        .flatten()
        .and_then(|(input, output, cache_read, cache_creation)| {
            ModelPricing::from_strings(&input, &output, &cache_read, &cache_creation).ok()
        })
}

/// 直接定价查询：只认精确匹配及命名空间/版本/日期/点号标准化后的精确匹配，
/// 不走推理档位回退，也不走 `LIKE 'base-%'` 前缀匹配，避免缺失基础定价时借用邻近档位价格。
fn find_direct_model_pricing_row(
    conn: &impl PricingLookup,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    let cleaned = clean_model_id_for_pricing(model_id);
    if is_placeholder_pricing_model(&cleaned) {
        return Ok(None);
    }

    let mut candidates = Vec::new();
    let mut queue = VecDeque::from([cleaned]);
    while let Some(candidate) = queue.pop_front() {
        if candidate.is_empty() || candidates.iter().any(|existing| existing == &candidate) {
            continue;
        }
        candidates.push(candidate.clone());
        if let Some(stripped) = strip_known_model_namespace(&candidate) {
            queue.push_back(stripped);
        }
        if let Some(stripped) = strip_claude_desktop_non_anthropic_prefix(&candidate) {
            queue.push_back(stripped);
        }
        if let Some(stripped) = strip_bedrock_model_version_suffix(&candidate) {
            queue.push_back(stripped);
        }
        if candidate.starts_with("claude-")
            && candidate.contains('.')
            && strip_claude_desktop_non_anthropic_prefix(&candidate).is_none()
        {
            queue.push_back(candidate.replace('.', "-"));
        }
        if let Some(stripped) = strip_model_date_suffix(&candidate) {
            queue.push_back(stripped);
        }
    }

    for candidate in &candidates {
        if let Some(row) = conn.exact(candidate)? {
            return Ok(Some(row));
        }
    }

    Ok(None)
}

pub(crate) fn find_model_pricing_row(
    conn: &Connection,
    model: &str,
) -> Result<Option<PricingRow>, AppError> {
    lookup_model_pricing(conn, model)
}

#[cfg(test)]
pub(super) fn statistics_model(conn: &Connection, model: &str) -> Result<String, AppError> {
    statistics_model_with(conn, model)
}

pub(super) fn lookup_model_pricing(
    conn: &impl PricingLookup,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    let candidates = model_pricing_candidates(model_id);
    if candidates.is_empty() {
        return Ok(None);
    }

    for candidate in &candidates {
        if let Some(row) = conn.exact(&candidate.model_id)? {
            return Ok(Some(row));
        }
    }

    for candidate in &candidates {
        if candidate.allow_prefix_match && should_try_pricing_prefix_match(&candidate.model_id) {
            if let Some(row) = conn.prefix(&candidate.model_id)? {
                return Ok(Some(row));
            }
        }
    }

    for candidate in &candidates {
        if let Some(row) = conn.dotted_claude_alias(&candidate.model_id)? {
            return Ok(Some(row));
        }
    }

    Ok(None)
}

type PricingRow = (String, String, String, String);

pub(super) trait PricingLookup {
    fn exact(&self, model: &str) -> Result<Option<PricingRow>, AppError>;
    fn prefix(&self, model: &str) -> Result<Option<PricingRow>, AppError>;
    fn dotted_claude_alias(&self, model: &str) -> Result<Option<PricingRow>, AppError>;
}

impl PricingLookup for Connection {
    fn exact(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        query_model_pricing_exact(self, model)
    }
    fn prefix(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        query_model_pricing_prefix(self, model)
    }
    fn dotted_claude_alias(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        query_model_pricing_dotted_claude_alias(self, model)
    }
}

fn dotted_claude_pricing_alias(model_id: &str) -> Option<String> {
    let model_id = model_id.to_ascii_lowercase();
    (model_id.starts_with("claude-")
        && model_id.contains('.')
        && strip_claude_desktop_non_anthropic_prefix(&model_id).is_none())
    .then(|| model_id.replace('.', "-"))
}

/// A statistics request owns one immutable pricing snapshot. Every reasoning
/// suffix lookup is then a hash lookup, and subsequent requests see all edits,
/// imports and transaction rollbacks without a second invalidation protocol.
pub(super) struct PricingCatalog {
    exact: HashMap<String, PricingRow>,
    prefixes: HashMap<String, PricingRow>,
    dotted_claude_aliases: HashMap<String, PricingRow>,
}

impl PricingCatalog {
    pub(super) fn load(conn: &Connection) -> Result<Self, AppError> {
        let mut stmt = conn.prepare(
            "SELECT model_id, input_cost_per_million, output_cost_per_million,
            cache_read_cost_per_million, cache_creation_cost_per_million FROM model_pricing
            ORDER BY LENGTH(model_id), rowid",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ),
            ))
        })?;
        let mut catalog = Self {
            exact: HashMap::new(),
            prefixes: HashMap::new(),
            dotted_claude_aliases: HashMap::new(),
        };
        for row in rows {
            let (model, pricing) = row?;
            let model = model.to_ascii_lowercase();
            if let Some(alias) = dotted_claude_pricing_alias(&model) {
                catalog
                    .dotted_claude_aliases
                    .entry(alias)
                    .or_insert_with(|| pricing.clone());
            }
            for (at, _) in model.match_indices('-') {
                catalog
                    .prefixes
                    .entry(model[..at].to_string())
                    .or_insert_with(|| pricing.clone());
            }
            catalog.exact.entry(model).or_insert(pricing);
        }
        Ok(catalog)
    }
}

impl PricingLookup for PricingCatalog {
    fn exact(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        Ok(self.exact.get(&model.to_ascii_lowercase()).cloned())
    }
    fn prefix(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        Ok(self.prefixes.get(&model.to_ascii_lowercase()).cloned())
    }
    fn dotted_claude_alias(&self, model: &str) -> Result<Option<PricingRow>, AppError> {
        Ok(self
            .dotted_claude_aliases
            .get(&model.to_ascii_lowercase())
            .cloned())
    }
}

fn query_model_pricing_dotted_claude_alias(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<PricingRow>, AppError> {
    let model_id = model_id.to_ascii_lowercase();
    if !model_id.starts_with("claude-") {
        return Ok(None);
    }
    let mut stmt = conn.prepare(
        "SELECT model_id, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id LIKE 'claude-%' AND instr(model_id, '.') > 0
         ORDER BY rowid",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            (
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ),
        ))
    })?;
    for row in rows {
        let (row_model, pricing) = row?;
        if dotted_claude_pricing_alias(&row_model).as_deref() == Some(model_id.as_str()) {
            return Ok(Some(pricing));
        }
    }
    Ok(None)
}

pub(super) fn query_model_pricing_exact(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id = ?1 COLLATE NOCASE ORDER BY rowid LIMIT 1",
        [model_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(format!("查询模型定价失败: {e}")))
}

pub(super) fn query_model_pricing_prefix(
    conn: &Connection,
    model_id: &str,
) -> Result<Option<(String, String, String, String)>, AppError> {
    let escaped = model_id
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let pattern = format!("{escaped}-%");
    conn.query_row(
        "SELECT input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         WHERE model_id LIKE ?1 ESCAPE '\\'
         ORDER BY LENGTH(model_id) ASC, rowid
         LIMIT 1",
        [pattern],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        },
    )
    .optional()
    .map_err(|e| AppError::Database(format!("查询模型前缀定价失败: {e}")))
}
