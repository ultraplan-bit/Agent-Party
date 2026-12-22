//! Claude 项目 MCP 禁用规则的规划和应用，保留用户规则。

use super::documents::ClaudeSettingsDocument;
use super::files::{ensure_regular_target, read_optional, text_hash, ProjectFileUndo};
use super::manifest::{save_manifest, ProjectManifest};
use super::mcp::{DesiredMcp, McpOperation};
use super::models::{plan_model_field_op, stage_model_field, ModelOperation};
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

pub(super) fn claude_mcp_denial_rules(settings: &Value) -> Result<Vec<Value>, AppError> {
    let Some(value) = settings.get("deniedMcpServers") else {
        return Ok(Vec::new());
    };
    let Some(rules) = value.as_array() else {
        return Err(AppError::Config(
            "Claude deniedMcpServers 必须是规则数组".into(),
        ));
    };
    if rules.iter().any(|rule| {
        let Some(rule) = rule.as_object() else {
            return true;
        };
        if rule.len() != 1 {
            return true;
        }
        match rule.iter().next() {
            Some((key, value)) if key == "serverName" || key == "serverUrl" => !value.is_string(),
            Some((key, value)) if key == "serverCommand" => !value
                .as_array()
                .is_some_and(|args| args.iter().all(Value::is_string)),
            _ => true,
        }
    }) {
        return Err(AppError::Config("Claude deniedMcpServers 每条规则必须包含一个 serverName、serverUrl 或 serverCommand 条件".into()));
    }
    Ok(rules.clone())
}

pub(super) fn claude_mcp_denial_group(rules: &[Value], id: &str) -> Option<Value> {
    let group: Vec<Value> = rules
        .iter()
        .filter(|rule| rule.get("serverName").and_then(Value::as_str) == Some(id))
        .cloned()
        .collect();
    (!group.is_empty()).then_some(Value::Array(group))
}

pub(super) fn claude_mcp_rule_matches(rule: &Value, id: &str, spec: Option<&Value>) -> bool {
    if rule.get("serverName").and_then(Value::as_str) == Some(id) {
        return true;
    }
    let Some(spec) = spec else { return false };
    if let (Some(pattern), Some(url)) = (
        rule.get("serverUrl").and_then(Value::as_str),
        spec.get("url").and_then(Value::as_str),
    ) {
        let pattern = format!("^{}$", regex::escape(pattern).replace("\\*", ".*"));
        if regex::Regex::new(&pattern).is_ok_and(|pattern| pattern.is_match(url)) {
            return true;
        }
    }
    if let (Some(expected), Some(command)) = (
        rule.get("serverCommand").and_then(Value::as_array),
        spec.get("command").and_then(Value::as_str),
    ) {
        let actual: Vec<Value> = std::iter::once(Value::String(command.into()))
            .chain(
                spec.get("args")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .cloned(),
            )
            .collect();
        return expected == &actual;
    }
    false
}

pub(super) fn plan_claude_mcp_denials(
    root: &Path,
    settings: &ClaudeSettingsDocument,
    manifest: &ProjectManifest,
    db: &Database,
    selected: &[String],
    desired: &DesiredMcp,
    warnings: &mut Vec<String>,
) -> Result<Vec<McpOperation>, AppError> {
    // https://code.claude.com/docs/en/settings-reference#deniedmcpservers:
    // project deny rules filter inherited user servers without changing global prefs.
    let rules = claude_mcp_denial_rules(&settings.root)?;
    let rows = db.get_mcp_server_rows()?;
    let global: HashSet<String> = rows
        .readable
        .values()
        .filter(|server| server.apps.is_enabled_for(&AppType::Claude))
        .map(|server| server.id.clone())
        .collect();
    let selected_set: HashSet<&str> = selected.iter().map(String::as_str).collect();
    let mut names: Vec<String> = global
        .iter()
        .cloned()
        .chain(manifest.claude_mcp_denials.keys().cloned())
        .chain(selected.iter().cloned())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    names.sort();
    let mut operations = Vec::new();
    for id in names {
        if desired.blocked_ids.contains(&id) {
            continue;
        }
        let previous = manifest.claude_mcp_denials.get(&id);
        let is_selected = selected_set.contains(id.as_str());
        let current = claude_mcp_denial_group(&rules, &id);
        let target = (!is_selected && (global.contains(&id) || previous.is_some()))
            .then(|| serde_json::json!([{ "serverName": id }]));
        let serialize = |value: &Value| {
            serde_json::to_string(value).map_err(|error| {
                AppError::Config(format!("序列化 Claude MCP 禁用规则失败: {error}"))
            })
        };
        let current_text = current.as_ref().map(serialize).transpose()?;
        let target_text = target.as_ref().map(serialize).transpose()?;
        let current_hash = current_text.as_deref().map(text_hash);
        let mut field = plan_model_field_op(
            &format!(".claude/settings.local.json#deniedMcpServers[{id}]"),
            Some(target_text),
            current_text,
            previous,
        )
        .ok_or_else(|| AppError::Config("缺少 Claude MCP 禁用规划".into()))?;
        if is_selected && current.is_some() && previous.is_none() {
            field.conflict = Some(ProjectDeployConflict {
                path: format!(".claude/settings.local.json#deniedMcpServers[{id}]"),
                reason: "项目中已有手写规则禁止所选 MCP".into(),
            });
            field.no_op = false;
        }
        operations.push(McpOperation {
            id,
            desired: target,
            desired_hash: field.desired_hash,
            current_hash,
            conflict: field.conflict,
            no_op: field.no_op,
        });
    }
    if !selected.is_empty() {
        for (source, path) in [
            (
                "Claude 用户设置",
                crate::config::get_claude_config_dir().join("settings.json"),
            ),
            (".claude/settings.json", root.join(".claude/settings.json")),
        ] {
            let source_rules = ensure_regular_target(&path)
                .and_then(|()| read_optional(&path))
                .and_then(|bytes| {
                    bytes
                        .map(|bytes| {
                            serde_json::from_slice::<Value>(&bytes).map_err(|error| {
                                AppError::Config(format!("读取 Claude MCP 规则失败: {error}"))
                            })
                        })
                        .transpose()
                })
                .and_then(|value| value.as_ref().map(claude_mcp_denial_rules).transpose());
            match source_rules {
                Ok(Some(source_rules)) => {
                    for id in selected {
                        if source_rules
                            .iter()
                            .any(|rule| claude_mcp_rule_matches(rule, id, desired.entries.get(id)))
                        {
                            warnings.push(format!("MCP '{id}' 被 {source} 的 deniedMcpServers 规则阻止；保留该规则不作修改"));
                        }
                    }
                }
                Err(_) => warnings.push(format!(
                    "{source} 的 MCP 禁用规则不可读，无法确认所选 MCP 是否可用"
                )),
                _ => {}
            }
        }
        for id in selected {
            if rules.iter().any(|rule| {
                rule.get("serverName").is_none()
                    && claude_mcp_rule_matches(rule, id, desired.entries.get(id))
            }) {
                warnings.push(format!(
                    "MCP '{id}' 被项目中的 serverCommand 或 serverUrl 禁用规则阻止；保留该手写规则"
                ));
            }
        }
    }
    Ok(operations)
}

pub(super) fn apply_claude_mcp_denials(
    root: &Path,
    settings: &mut ClaudeSettingsDocument,
    manifest: &mut ProjectManifest,
    operations: &[McpOperation],
    resolution: Option<ConflictResolution>,
    changed: &mut Vec<String>,
    undo: &mut Vec<ProjectFileUndo>,
) -> Result<(), AppError> {
    if operations.is_empty() || matches!(resolution, Some(ConflictResolution::Skip)) {
        return Ok(());
    }
    let original = read_optional(&settings.path)?;
    for operation in operations {
        let mut owned = manifest.claude_mcp_denials.get(&operation.id).cloned();
        let field = ModelOperation {
            desired: None,
            desired_hash: operation.desired_hash.clone(),
            conflict: operation.conflict.clone(),
            no_op: operation.no_op,
        };
        if stage_model_field(&field, resolution, &mut owned) {
            let rules = settings
                .root
                .as_object_mut()
                .ok_or_else(|| AppError::Config("Claude 项目设置必须是对象".into()))?
                .entry("deniedMcpServers")
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| AppError::Config("Claude deniedMcpServers 必须是数组".into()))?;
            rules.retain(|rule| {
                rule.get("serverName").and_then(Value::as_str) != Some(operation.id.as_str())
            });
            if let Some(Value::Array(target)) = operation.desired.as_ref() {
                rules.extend(target.iter().cloned());
            }
            settings.changed = true;
        }
        match owned {
            Some(hash) => {
                manifest
                    .claude_mcp_denials
                    .insert(operation.id.clone(), hash);
            }
            None => {
                manifest.claude_mcp_denials.remove(&operation.id);
            }
        }
    }
    save_manifest(root, "claude", manifest)?;
    if let Some(hash) = settings.save(root)? {
        undo.push(ProjectFileUndo {
            path: settings.path.clone(),
            original,
            applied_hash: Some(hash),
        });
        if !changed
            .iter()
            .any(|path| path == ".claude/settings.local.json")
        {
            changed.push(".claude/settings.local.json".into());
        }
    }
    Ok(())
}
