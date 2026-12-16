//! 统一供应商库 + Agent 绑定 + OMO 预设的数据访问层。

use super::{Rows, UnreadableEntry};
use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::provider::adapter::{check_compatibility, compile_for_app, decompose_for_app};
use crate::provider::{
    EndpointChanges, Provider, ProviderAppBinding, ProviderAuth, ProviderMeta, ProviderProtocol,
    ProviderReference, TargetMode, UnifiedConnection, UnifiedProvider, UsageScript,
};
use crate::settings::CustomEndpoint;
use indexmap::IndexMap;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
#[path = "providers_tests.rs"]
mod tests;

const UNIFIED_SELECT: &str = "SELECT id, name, protocol, category, connection_config, website_url, created_at, sort_index, notes, icon, icon_color, billing_multiplier, limit_daily_usd, limit_monthly_usd, usage_script, meta, updated_at FROM providers";

const BINDING_SELECT: &str = "SELECT provider_id, app_type, is_current, in_failover_queue, sort_index, enabled_in_live, provider_key, app_config, app_meta FROM provider_app_bindings";

fn is_omo_category(category: Option<&str>) -> bool {
    matches!(category, Some("omo" | "omo-slim"))
}

fn row_to_unified(row: &rusqlite::Row<'_>) -> rusqlite::Result<UnifiedProvider> {
    let id: String = row.get(0)?;
    let entry = format!("供应商 {id}");
    let protocol_raw: String = row.get(2)?;
    let protocol = ProviderProtocol::parse(&protocol_raw).unwrap_or_default();
    let connection: UnifiedConnection = super::json_column(row, 4, &entry)?;
    let usage_script_raw: Option<String> = row.get(14)?;
    let usage_script: Option<UsageScript> = match usage_script_raw {
        Some(raw) if !raw.trim().is_empty() => Some(serde_json::from_str(&raw).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(
                14,
                rusqlite::types::Type::Text,
                format!("{entry} 的 usage_script 无法解析: {e}").into(),
            )
        })?),
        _ => None,
    };
    let meta: ProviderMeta = super::json_column(row, 15, &entry)?;
    let billing_raw: Option<String> = row.get(11)?;
    let billing_multiplier = billing_raw.filter(|v| !v.is_empty() && v != "1.0");

    Ok(UnifiedProvider {
        id,
        name: row.get(1)?,
        protocol,
        category: row.get(3)?,
        connection,
        endpoints: HashMap::new(),
        website_url: row.get(5)?,
        created_at: row.get(6)?,
        sort_index: row.get(7)?,
        notes: row.get(8)?,
        icon: row.get(9)?,
        icon_color: row.get(10)?,
        billing_multiplier,
        limit_daily_usd: row.get(12)?,
        limit_monthly_usd: row.get(13)?,
        usage_script,
        meta: Some(meta),
        updated_at: row.get(16)?,
    })
}

fn row_to_binding(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderAppBinding> {
    let provider_id: String = row.get(0)?;
    let app_type: String = row.get(1)?;
    let entry = format!("供应商绑定 {provider_id}/{app_type}");
    Ok(ProviderAppBinding {
        provider_id,
        app_type,
        is_current: row.get(2)?,
        in_failover_queue: row.get(3)?,
        sort_index: row.get(4)?,
        enabled_in_live: row.get(5)?,
        provider_key: row.get(6)?,
        app_config: super::json_column(row, 7, &entry)?,
        app_meta: super::json_column(row, 8, &entry)?,
    })
}

fn row_to_omo_provider(row: &rusqlite::Row<'_>) -> rusqlite::Result<Provider> {
    let id: String = row.get(0)?;
    let entry = format!("OMO 预设 {id}");
    Ok(Provider {
        id,
        category: Some(row.get(1)?),
        name: row.get(2)?,
        settings_config: super::json_column(row, 3, &entry)?,
        notes: row.get(4)?,
        created_at: row.get(5)?,
        sort_index: row.get(6)?,
        meta: Some(super::json_column::<ProviderMeta>(row, 7, &entry)?),
        website_url: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    })
}

fn load_endpoints_map(
    conn: &Connection,
    provider_ids: Option<&HashSet<String>>,
) -> Result<HashMap<String, HashMap<String, CustomEndpoint>>, AppError> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT provider_id, url, added_at
             FROM provider_endpoints
             ORDER BY added_at ASC, url ASC",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
            ))
        })
        .map_err(|e| AppError::Database(e.to_string()))?;

    let mut map: HashMap<String, HashMap<String, CustomEndpoint>> = HashMap::new();
    for row in rows {
        let (provider_id, url, added_at) = row.map_err(|e| AppError::Database(e.to_string()))?;
        if let Some(filter) = provider_ids {
            if !filter.contains(&provider_id) {
                continue;
            }
        }
        map.entry(provider_id).or_default().insert(
            url.clone(),
            CustomEndpoint {
                url,
                added_at: added_at.unwrap_or(0),
                last_used: None,
            },
        );
    }
    Ok(map)
}

fn load_bindings_for_app(
    conn: &Connection,
    app_type: &AppType,
) -> Result<HashMap<String, Result<ProviderAppBinding, UnreadableEntry>>, AppError> {
    let mut stmt = conn
        .prepare_cached(&format!("{BINDING_SELECT} WHERE app_type = ?1"))
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map(params![app_type], |row| {
            let pid: String = row.get(0)?;
            match row_to_binding(row) {
                Ok(b) => Ok((pid, Ok(b))),
                Err(rusqlite::Error::FromSqlConversionFailure(_, _, err)) => Ok((
                    pid.clone(),
                    Err(UnreadableEntry {
                        id: pid,
                        name: String::new(),
                        error: err.to_string(),
                    }),
                )),
                Err(e) => Err(e),
            }
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    let mut map = HashMap::new();
    for item in rows {
        let (pid, res) = item.map_err(|e| AppError::Database(e.to_string()))?;
        map.insert(pid, res);
    }
    Ok(map)
}

fn visible_in_app_view(
    unified: &UnifiedProvider,
    app_type: &AppType,
    has_binding: bool,
) -> bool {
    if has_binding {
        return true;
    }
    // Additive 与纯启动型 Agent（Agy）只默认展示已绑定条目，避免未绑定库项被自动灌进原生文件。
    if app_type.spec().additive || matches!(app_type, AppType::Agy) {
        return false;
    }
    // 专属官方入口只对对应官方 App 可见（可跨路由的托管 OAuth 在代理模式下也可见）。
    if let Some(owner) = unified.connection.official_app.as_deref() {
        if owner != app_type.as_str() {
            let reusable_oauth = matches!(
                &unified.connection.auth,
                ProviderAuth::ManagedAccount { auth_provider, .. }
                    if matches!(auth_provider.as_str(), "codex_oauth" | "github_copilot" | "xai_oauth")
            );
            return reusable_oauth && app_type.spec().route_mode;
        }
        return true;
    }
    // 通用统一供应商：只要直连或本地路由任一模式兼容该 Agent，即自动可见并转译。
    let direct_ok = check_compatibility(unified, app_type, TargetMode::GlobalDirect).compatible;
    let proxy_ok = app_type.spec().route_mode
        && check_compatibility(unified, app_type, TargetMode::GlobalProxy).compatible;
    direct_ok || proxy_ok
}

fn preserve_equivalent_json(new_json: String, stored_json: &str) -> String {
    if new_json != stored_json
        && matches!(
            (
                serde_json::from_str::<serde_json::Value>(&new_json),
                serde_json::from_str::<serde_json::Value>(stored_json),
            ),
            (Ok(new), Ok(old)) if new == old
        )
    {
        stored_json.to_string()
    } else {
        new_json
    }
}

impl Database {
    // ─── 统一供应商库一等 DAO ─────────────────────────────────────────

    pub fn get_unified_provider_rows(&self) -> Result<Rows<UnifiedProvider>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare_cached(&format!(
                "{UNIFIED_SELECT} ORDER BY COALESCE(sort_index, 999999), created_at ASC, id ASC"
            ))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let iter = stmt
            .query_map([], |row| super::read_row(row, row_to_unified))
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut readable = IndexMap::new();
        let mut unreadable = Vec::new();
        for res in iter {
            match res.map_err(|e| AppError::Database(e.to_string()))? {
                Ok(p) => {
                    readable.insert(p.id.clone(), p);
                }
                Err(entry) => unreadable.push(entry),
            }
        }
        if !readable.is_empty() {
            let endpoints = load_endpoints_map(&conn, None)?;
            for (pid, eps) in endpoints {
                if let Some(p) = readable.get_mut(&pid) {
                    p.endpoints = eps;
                }
            }
        }
        Ok(Rows {
            readable,
            unreadable,
        })
    }

    pub fn get_all_unified_providers(&self) -> Result<IndexMap<String, UnifiedProvider>, AppError> {
        self.get_unified_provider_rows()?.into_strict()
    }

    pub fn get_unified_provider(&self, id: &str) -> Result<Option<UnifiedProvider>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut provider = match conn
            .query_row(
                &format!("{UNIFIED_SELECT} WHERE id = ?1"),
                params![id],
                row_to_unified,
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?
        {
            Some(p) => p,
            None => return Ok(None),
        };
        let mut filter = HashSet::new();
        filter.insert(provider.id.clone());
        if let Some(eps) = load_endpoints_map(&conn, Some(&filter))?.remove(&provider.id) {
            provider.endpoints = eps;
        }
        Ok(Some(provider))
    }

    pub fn unified_provider_exists(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn save_unified_provider(
        &self,
        provider: &UnifiedProvider,
        endpoint_changes: Option<&EndpointChanges>,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT connection_config, meta FROM providers WHERE id = ?1",
                params![provider.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut conn_json = serde_json::to_string(&provider.connection)
            .map_err(|e| AppError::Database(format!("Failed to serialize connection: {e}")))?;
        let mut meta_clone = provider.meta.clone().unwrap_or_default();
        meta_clone.custom_endpoints.clear();
        let mut meta_json = serde_json::to_string(&meta_clone)
            .map_err(|e| AppError::Database(format!("Failed to serialize meta: {e}")))?;
        let usage_script_json = provider
            .usage_script
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Database(format!("Failed to serialize usage_script: {e}")))?;
        let billing = provider
            .billing_multiplier
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("1.0")
            .to_string();
        let updated_at = provider
            .updated_at
            .or_else(|| Some(chrono::Utc::now().timestamp_millis()));

        if let Some((stored_conn, stored_meta)) = existing {
            conn_json = preserve_equivalent_json(conn_json, &stored_conn);
            meta_json = preserve_equivalent_json(meta_json, &stored_meta);
            tx.execute(
                "UPDATE providers SET
                    name = ?1,
                    protocol = ?2,
                    category = ?3,
                    connection_config = ?4,
                    website_url = ?5,
                    created_at = ?6,
                    sort_index = ?7,
                    notes = ?8,
                    icon = ?9,
                    icon_color = ?10,
                    billing_multiplier = ?11,
                    limit_daily_usd = ?12,
                    limit_monthly_usd = ?13,
                    usage_script = ?14,
                    meta = ?15,
                    updated_at = ?16
                WHERE id = ?17
                  AND (name IS NOT ?1 OR protocol IS NOT ?2 OR category IS NOT ?3
                       OR connection_config IS NOT ?4 OR website_url IS NOT ?5
                       OR created_at IS NOT ?6 OR sort_index IS NOT ?7
                       OR notes IS NOT ?8 OR icon IS NOT ?9 OR icon_color IS NOT ?10
                       OR billing_multiplier IS NOT ?11 OR limit_daily_usd IS NOT ?12
                       OR limit_monthly_usd IS NOT ?13 OR usage_script IS NOT ?14
                       OR meta IS NOT ?15)",
                params![
                    provider.name,
                    provider.protocol.as_str(),
                    provider.category,
                    conn_json,
                    provider.website_url,
                    provider.created_at,
                    provider.sort_index,
                    provider.notes,
                    provider.icon,
                    provider.icon_color,
                    billing,
                    provider.limit_daily_usd,
                    provider.limit_monthly_usd,
                    usage_script_json,
                    meta_json,
                    updated_at,
                    provider.id,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        } else {
            tx.execute(
                "INSERT INTO providers (
                    id, name, protocol, category, connection_config, website_url,
                    created_at, sort_index, notes, icon, icon_color,
                    billing_multiplier, limit_daily_usd, limit_monthly_usd,
                    usage_script, meta, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                params![
                    provider.id,
                    provider.name,
                    provider.protocol.as_str(),
                    provider.category,
                    conn_json,
                    provider.website_url,
                    provider.created_at,
                    provider.sort_index,
                    provider.notes,
                    provider.icon,
                    provider.icon_color,
                    billing,
                    provider.limit_daily_usd,
                    provider.limit_monthly_usd,
                    usage_script_json,
                    meta_json,
                    updated_at,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

            for (url, ep) in &provider.endpoints {
                tx.execute(
                    "INSERT INTO provider_endpoints (provider_id, url, added_at) VALUES (?1, ?2, ?3)",
                    params![provider.id, url, ep.added_at],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }

        if let Some(changes) = endpoint_changes {
            apply_endpoint_changes_on_tx(&tx, &provider.id, changes)?;
        }

        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn delete_unified_provider(&self, id: &str) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = conn
            .execute("DELETE FROM providers WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected > 0)
    }

    pub fn get_provider_app_binding(
        &self,
        provider_id: &str,
        app_type: &AppType,
    ) -> Result<Option<ProviderAppBinding>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            &format!("{BINDING_SELECT} WHERE provider_id = ?1 AND app_type = ?2"),
            params![provider_id, app_type],
            row_to_binding,
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn get_all_provider_bindings(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderAppBinding>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(&format!(
                "{BINDING_SELECT} WHERE provider_id = ?1 ORDER BY app_type ASC"
            ))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map(params![provider_id], row_to_binding)
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn save_provider_app_binding(&self, binding: &ProviderAppBinding) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let app_config_json = serde_json::to_string(&binding.app_config)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_config: {e}")))?;
        let mut meta = binding.app_meta.clone();
        meta.custom_endpoints.clear();
        let app_meta_json = serde_json::to_string(&meta)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_meta: {e}")))?;

        conn.execute(
            "INSERT INTO provider_app_bindings (
                provider_id, app_type, is_current, in_failover_queue,
                sort_index, enabled_in_live, provider_key, app_config, app_meta
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(provider_id, app_type) DO UPDATE SET
                is_current = excluded.is_current,
                in_failover_queue = excluded.in_failover_queue,
                sort_index = excluded.sort_index,
                enabled_in_live = excluded.enabled_in_live,
                provider_key = excluded.provider_key,
                app_config = excluded.app_config,
                app_meta = excluded.app_meta",
            params![
                binding.provider_id,
                binding.app_type,
                binding.is_current,
                binding.in_failover_queue,
                binding.sort_index,
                binding.enabled_in_live,
                binding.provider_key,
                app_config_json,
                app_meta_json,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn delete_provider_app_binding(
        &self,
        provider_id: &str,
        app_type: &AppType,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM provider_app_bindings WHERE provider_id = ?1 AND app_type = ?2",
            params![provider_id, app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 全域引用检查：返回所有正在引用该统一供应商的 Agent 运行态、故障转移队列、
    /// Additive 分发绑定、全局方案和项目方案（含项目 CPA 聚合列表）。
    pub fn find_provider_references(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderReference>, AppError> {
        let mut refs = Vec::new();
        // 1. 检查所有 Agent 的当前直连/代理路由/Stack 成员
        for app in AppType::ALL {
            if matches!(app, AppType::Agy) {
                continue;
            }
            if !app.spec().additive {
                if let Ok(Some(direct_id)) = crate::mode::current::provider_for(
                    self,
                    &app,
                    crate::mode::current::Purpose::Direct,
                ) {
                    if direct_id == provider_id {
                        refs.push(ProviderReference {
                            kind: "current_direct".into(),
                            scope: app.as_str().into(),
                            label: app.as_str().into(),
                        });
                    }
                }
                if app.spec().route_mode {
                    let state = crate::mode::current::mode_state(&app);
                    if state.is_proxy() && state.proxy_route.as_deref() == Some(provider_id) {
                        refs.push(ProviderReference {
                            kind: "proxy_route".into(),
                            scope: app.as_str().into(),
                            label: app.as_str().into(),
                        });
                    }
                }
                if app.spec().stack
                    && crate::mode::stack::is_member(&app, provider_id).unwrap_or(false)
                {
                    refs.push(ProviderReference {
                        kind: "stack_member".into(),
                        scope: app.as_str().into(),
                        label: app.as_str().into(),
                    });
                }
            }
        }

        // 2. 检查 provider_app_bindings 中的故障转移队列与 Additive live 分发
        for binding in self.get_all_provider_bindings(provider_id)? {
            if binding.in_failover_queue {
                refs.push(ProviderReference {
                    kind: "failover_queue".into(),
                    scope: binding.app_type.clone(),
                    label: binding.app_type.clone(),
                });
            }
            if binding.enabled_in_live {
                refs.push(ProviderReference {
                    kind: "additive_live".into(),
                    scope: binding.app_type.clone(),
                    label: binding.app_type.clone(),
                });
            }
        }

        // 3. 检查所有全局方案与项目方案（含项目 CPA 聚合成员）
        for profile in self.get_all_profiles()? {
            let Ok(payload) =
                serde_json::from_str::<crate::services::profile::ProfilePayload>(&profile.payload)
            else {
                continue;
            };
            for scope in crate::services::profile::ProfileScope::ALL {
                let app = &scope.apps()[0];
                if payload.providers.get(app).and_then(Option::as_deref) == Some(provider_id) {
                    refs.push(ProviderReference {
                        kind: match profile.target {
                            crate::database::ProfileTarget::Global => "global_profile".into(),
                            crate::database::ProfileTarget::Project => "project_profile".into(),
                        },
                        scope: scope.as_str().into(),
                        label: profile.name.clone(),
                    });
                }
            }
            if payload
                .claude_project_proxy_members
                .as_ref()
                .is_some_and(|members| members.iter().any(|id| id == provider_id))
            {
                refs.push(ProviderReference {
                    kind: "project_proxy_member".into(),
                    scope: "claude".into(),
                    label: profile.name.clone(),
                });
            }
        }

        Ok(refs)
    }

    // ─── 按 Agent 视角的编译/转译兼容 DAO ────────────────────────────

    /// Detach Codex providers bound to these deleted local accounts, atomically.
    pub(crate) fn unbind_codex_managed_accounts(
        &self,
        account_ids: &[String],
    ) -> Result<Vec<String>, AppError> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let rows = {
            let mut stmt = tx
                .prepare(
                    "SELECT p.id, p.connection_config, p.category, b.app_config, b.app_meta
                     FROM providers p
                     INNER JOIN provider_app_bindings b
                       ON b.provider_id = p.id AND b.app_type = 'codex'
                     WHERE json_extract(p.connection_config, '$.auth.type') = 'managed_account'
                       AND json_extract(p.connection_config, '$.auth.authProvider') = 'codex_oauth'
                     ORDER BY p.id",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                    ))
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?
        };

        let mut affected = Vec::new();
        for (id, conn_text, category, app_config_text, app_meta_text) in rows {
            let parse_err =
                |e: serde_json::Error| AppError::Database(format!("供应商 {id} 配置无效: {e}"));
            let mut unified_conn: UnifiedConnection =
                serde_json::from_str(&conn_text).map_err(parse_err)?;
            let matched = matches!(
                &unified_conn.auth,
                ProviderAuth::ManagedAccount {
                    auth_provider,
                    account_id: Some(bound),
                } if auth_provider == "codex_oauth"
                    && account_ids.iter().any(|candidate| candidate.trim() == bound.trim())
            );
            if !matched {
                continue;
            }
            unified_conn.auth = ProviderAuth::NativeLogin;
            let next_category = if category.is_none() {
                Some("official".to_string())
            } else {
                category
            };
            let next_conn_text =
                serde_json::to_string(&unified_conn).map_err(|e| AppError::Config(e.to_string()))?;
            let stored_meta: String = tx
                .query_row("SELECT meta FROM providers WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .map_err(|e| AppError::Database(e.to_string()))?;
            let mut root_meta: serde_json::Value =
                serde_json::from_str(&stored_meta).map_err(parse_err)?;
            if let Some(obj) = root_meta.as_object_mut() {
                obj.remove("authBinding");
            }
            tx.execute(
                "UPDATE providers SET connection_config = ?1, category = ?2, meta = ?3 WHERE id = ?4",
                params![next_conn_text, next_category, root_meta.to_string(), id],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

            if let (Some(cfg_text), Some(meta_text)) = (app_config_text, app_meta_text) {
                let mut cfg: serde_json::Value =
                    serde_json::from_str(&cfg_text).map_err(parse_err)?;
                let mut meta: serde_json::Value =
                    serde_json::from_str(&meta_text).map_err(parse_err)?;
                if let Some(obj) = meta.as_object_mut() {
                    obj.remove("authBinding");
                }
                if let Some(obj) = cfg.as_object_mut() {
                    obj.insert("auth".to_string(), serde_json::json!({}));
                }
                tx.execute(
                    "UPDATE provider_app_bindings SET app_config = ?1, app_meta = ?2
                     WHERE provider_id = ?3 AND app_type = 'codex'",
                    params![cfg.to_string(), meta.to_string(), id],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
            affected.push(id);
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(affected)
    }

    pub fn get_all_providers(
        &self,
        app_type: &AppType,
    ) -> Result<IndexMap<String, Provider>, AppError> {
        self.load_providers(app_type, false)?.into_strict()
    }

    pub fn get_provider_rows(&self, app_type: &AppType) -> Result<Rows<Provider>, AppError> {
        self.load_providers(app_type, false)
    }

    pub fn get_unreadable_provider(
        &self,
        app_type: &AppType,
        id: &str,
    ) -> Result<Option<UnreadableEntry>, AppError> {
        Ok(self.read_provider(app_type, id)?.and_then(Result::err))
    }

    pub fn read_provider(
        &self,
        app_type: &AppType,
        id: &str,
    ) -> Result<Option<Result<Provider, UnreadableEntry>>, AppError> {
        let conn = lock_conn!(self.conn);
        if matches!(app_type, AppType::OpenCode) {
            if let Some(omo) = conn
                .query_row(
                    "SELECT id, category, name, settings_config, notes, created_at, sort_index, meta
                     FROM omo_presets WHERE id = ?1",
                    params![id],
                    |row| super::read_row(row, row_to_omo_provider),
                )
                .optional()
                .map_err(|e| AppError::Database(e.to_string()))?
            {
                return Ok(Some(omo));
            }
        }

        let unified_row = conn
            .query_row(
                &format!("{UNIFIED_SELECT} WHERE id = ?1"),
                params![id],
                |row| super::read_row(row, row_to_unified),
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let Some(unified_res) = unified_row else {
            return Ok(None);
        };
        let mut unified = match unified_res {
            Ok(p) => p,
            Err(entry) => return Ok(Some(Err(entry))),
        };

        let binding_row = conn
            .query_row(
                &format!("{BINDING_SELECT} WHERE provider_id = ?1 AND app_type = ?2"),
                params![id, app_type],
                |row| {
                    let pid: String = row.get(0)?;
                    match row_to_binding(row) {
                        Ok(b) => Ok(Ok(b)),
                        Err(rusqlite::Error::FromSqlConversionFailure(_, _, err)) => {
                            Ok(Err(UnreadableEntry {
                                id: pid,
                                name: unified.name.clone(),
                                error: err.to_string(),
                            }))
                        }
                        Err(e) => Err(e),
                    }
                },
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let binding = match binding_row {
            Some(Ok(b)) => Some(b),
            Some(Err(entry)) => return Ok(Some(Err(entry))),
            None => None,
        };

        if !visible_in_app_view(&unified, app_type, binding.is_some()) {
            // 若调用方显式按 id 请求（例如跨 Agent 方案引用或项目直连），仍允许非互斥官方条目编译返回。
            if let Some(owner) = unified.connection.official_app.as_deref() {
                if owner != app_type.as_str() {
                    let reusable_oauth = matches!(
                        &unified.connection.auth,
                        ProviderAuth::ManagedAccount { auth_provider, .. }
                            if matches!(auth_provider.as_str(), "codex_oauth" | "github_copilot" | "xai_oauth")
                    );
                    if !reusable_oauth {
                        return Ok(None);
                    }
                }
            }
        }

        let mut filter = HashSet::new();
        filter.insert(unified.id.clone());
        if let Some(eps) = load_endpoints_map(&conn, Some(&filter))?.remove(&unified.id) {
            unified.endpoints = eps;
        }
        Ok(Some(Ok(compile_for_app(
            &unified,
            app_type,
            binding.as_ref(),
        ))))
    }

    pub fn provider_exists(&self, id: &str, app_type: &AppType) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        if matches!(app_type, AppType::OpenCode) {
            let in_omo: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM omo_presets WHERE id = ?1)",
                    params![id],
                    |row| row.get(0),
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            if in_omo {
                return Ok(true);
            }
        }
        let has_binding: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_app_bindings WHERE provider_id = ?1 AND app_type = ?2)",
                params![id, app_type],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if has_binding {
            return Ok(true);
        }
        let in_library: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(in_library)
    }

    pub(super) fn load_providers(
        &self,
        app_type: &AppType,
        failover_only: bool,
    ) -> Result<Rows<Provider>, AppError> {
        let conn = lock_conn!(self.conn);
        let bindings = load_bindings_for_app(&conn, app_type)?;
        let endpoints_map = load_endpoints_map(&conn, None)?;

        let mut stmt = conn
            .prepare_cached(&format!(
                "{UNIFIED_SELECT} ORDER BY COALESCE(sort_index, 999999), created_at ASC, id ASC"
            ))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let iter = stmt
            .query_map([], |row| super::read_row(row, row_to_unified))
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut items: Vec<(Option<usize>, Option<i64>, String, Provider)> = Vec::new();
        let mut unreadable = Vec::new();

        for row_res in iter {
            let mut unified = match row_res.map_err(|e| AppError::Database(e.to_string()))? {
                Ok(u) => u,
                Err(entry) => {
                    if !failover_only {
                        unreadable.push(entry);
                    }
                    continue;
                }
            };

            let binding = match bindings.get(&unified.id) {
                Some(Ok(b)) => Some(b),
                Some(Err(entry)) => {
                    unreadable.push(UnreadableEntry {
                        id: unified.id.clone(),
                        name: unified.name.clone(),
                        error: entry.error.clone(),
                    });
                    continue;
                }
                None => None,
            };

            if failover_only {
                if !binding.is_some_and(|b| b.in_failover_queue) {
                    continue;
                }
            } else if !visible_in_app_view(&unified, app_type, binding.is_some()) {
                continue;
            }

            if let Some(eps) = endpoints_map.get(&unified.id) {
                unified.endpoints = eps.clone();
            }
            let compiled = compile_for_app(&unified, app_type, binding);
            let sort_key = binding.and_then(|b| b.sort_index).or(unified.sort_index);
            items.push((sort_key, unified.created_at, unified.id.clone(), compiled));
        }

        if !failover_only && matches!(app_type, AppType::OpenCode) {
            let mut omo_stmt = conn
                .prepare_cached(
                    "SELECT id, category, name, settings_config, notes, created_at, sort_index, meta
                     FROM omo_presets
                     ORDER BY COALESCE(sort_index, 999999), created_at ASC, id ASC",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            let omo_iter = omo_stmt
                .query_map([], |row| super::read_row(row, row_to_omo_provider))
                .map_err(|e| AppError::Database(e.to_string()))?;
            for res in omo_iter {
                match res.map_err(|e| AppError::Database(e.to_string()))? {
                    Ok(p) => items.push((p.sort_index, p.created_at, p.id.clone(), p)),
                    Err(entry) => unreadable.push(entry),
                }
            }
        }

        if failover_only {
            items.sort_by(|a, b| {
                a.0.unwrap_or(999_999)
                    .cmp(&b.0.unwrap_or(999_999))
                    .then_with(|| a.2.cmp(&b.2))
            });
        } else {
            items.sort_by(|a, b| {
                a.0.unwrap_or(999_999)
                    .cmp(&b.0.unwrap_or(999_999))
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
        }

        let mut providers = IndexMap::with_capacity(items.len());
        for (_, _, id, provider) in items {
            providers.insert(id, provider);
        }

        Ok(Rows {
            readable: providers,
            unreadable,
        })
    }

    pub fn get_current_provider(&self, app_type: &AppType) -> Result<Option<String>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT provider_id FROM provider_app_bindings
             WHERE app_type = ?1 AND is_current = 1 LIMIT 1",
            params![app_type],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn get_provider_by_id(
        &self,
        id: &str,
        app_type: &AppType,
    ) -> Result<Option<Provider>, AppError> {
        match self.read_provider(app_type, id)? {
            Some(Ok(provider)) => Ok(Some(provider)),
            Some(Err(entry)) => Err(AppError::Database(entry.error)),
            None => Ok(None),
        }
    }

    pub fn update_provider_sort_indexes(
        &self,
        app_type: &AppType,
        updates: &[(String, usize)],
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;
        for (id, sort_index) in updates {
            let updated_binding = tx
                .execute(
                    "UPDATE provider_app_bindings SET sort_index = ?1
                     WHERE provider_id = ?2 AND app_type = ?3",
                    params![sort_index, id, app_type],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            if updated_binding == 0 {
                // 库内尚未建立显式绑定时，若存在该统一供应商则写入绑定排序并同步库默认排序。
                let exists: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
                        params![id],
                        |r| r.get(0),
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                if exists {
                    tx.execute(
                        "INSERT INTO provider_app_bindings (provider_id, app_type, sort_index)
                         VALUES (?1, ?2, ?3)",
                        params![id, app_type, sort_index],
                    )
                    .map_err(|e| AppError::Database(e.to_string()))?;
                }
            }
            tx.execute(
                "UPDATE providers SET sort_index = ?1 WHERE id = ?2",
                params![sort_index, id],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            if matches!(app_type, AppType::OpenCode) {
                tx.execute(
                    "UPDATE omo_presets SET sort_index = ?1 WHERE id = ?2",
                    params![sort_index, id],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn save_provider(&self, app_type: &AppType, provider: &Provider) -> Result<(), AppError> {
        self.save_provider_row(app_type, provider, None, None)
    }

    pub(crate) fn update_provider_connection(
        &self,
        app_type: &AppType,
        provider: &Provider,
        changes: &EndpointChanges,
        stale_profile: Option<&str>,
    ) -> Result<(), AppError> {
        self.save_provider_row(app_type, provider, Some(changes), stale_profile)
    }

    fn save_provider_row(
        &self,
        app_type: &AppType,
        provider: &Provider,
        changes: Option<&EndpointChanges>,
        stale_profile: Option<&str>,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        // OpenCode OMO / OMO-Slim 编排预设独立存储在 omo_presets 表，不进入统一供应商库。
        if matches!(app_type, AppType::OpenCode) && is_omo_category(provider.category.as_deref()) {
            let category = provider.category.as_deref().unwrap_or("omo");
            let settings_json = serde_json::to_string(&provider.settings_config)
                .map_err(|e| AppError::Database(format!("Failed to serialize settings: {e}")))?;
            let meta_json = serde_json::to_string(&provider.meta.clone().unwrap_or_default())
                .map_err(|e| AppError::Database(format!("Failed to serialize meta: {e}")))?;
            let existing: Option<(bool, String)> = tx
                .query_row(
                    "SELECT is_current, meta FROM omo_presets WHERE id = ?1",
                    params![provider.id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| AppError::Database(e.to_string()))?;
            if let Some((is_current, stored_meta)) = existing {
                let meta_json = preserve_equivalent_json(meta_json, &stored_meta);
                tx.execute(
                    "UPDATE omo_presets SET
                        category = ?1, name = ?2, settings_config = ?3, notes = ?4,
                        created_at = ?5, sort_index = ?6, meta = ?7, is_current = ?8
                     WHERE id = ?9
                       AND (category IS NOT ?1 OR name IS NOT ?2 OR settings_config IS NOT ?3
                            OR notes IS NOT ?4 OR created_at IS NOT ?5 OR sort_index IS NOT ?6
                            OR meta IS NOT ?7 OR is_current IS NOT ?8)",
                    params![
                        category,
                        provider.name,
                        settings_json,
                        provider.notes,
                        provider.created_at,
                        provider.sort_index,
                        meta_json,
                        is_current,
                        provider.id,
                    ],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            } else {
                tx.execute(
                    "INSERT INTO omo_presets (
                        id, category, name, settings_config, notes, created_at, sort_index, meta, is_current
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                    params![
                        provider.id,
                        category,
                        provider.name,
                        settings_json,
                        provider.notes,
                        provider.created_at,
                        provider.sort_index,
                        meta_json,
                    ],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
            tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
            return Ok(());
        }

        let (unified, binding) = decompose_for_app(app_type, provider);

        let existing_unified: Option<(String, String)> = tx
            .query_row(
                "SELECT connection_config, meta FROM providers WHERE id = ?1",
                params![unified.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?;

        if changes.is_some() && existing_unified.is_none() {
            return Err(AppError::InvalidInput("供应商不存在".into()));
        }

        let mut conn_json = serde_json::to_string(&unified.connection)
            .map_err(|e| AppError::Database(format!("Failed to serialize connection: {e}")))?;
        let mut meta_json = serde_json::to_string(&unified.meta.clone().unwrap_or_default())
            .map_err(|e| AppError::Database(format!("Failed to serialize meta: {e}")))?;
        let usage_script_json = unified
            .usage_script
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| AppError::Database(format!("Failed to serialize usage_script: {e}")))?;
        let billing = unified
            .billing_multiplier
            .as_deref()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or("1.0")
            .to_string();

        if let Some((stored_conn, stored_meta)) = existing_unified {
            conn_json = preserve_equivalent_json(conn_json, &stored_conn);
            meta_json = preserve_equivalent_json(meta_json, &stored_meta);
            tx.execute(
                "UPDATE providers SET
                    name = ?1,
                    protocol = ?2,
                    category = ?3,
                    connection_config = ?4,
                    website_url = ?5,
                    created_at = ?6,
                    sort_index = ?7,
                    notes = ?8,
                    icon = ?9,
                    icon_color = ?10,
                    billing_multiplier = ?11,
                    limit_daily_usd = ?12,
                    limit_monthly_usd = ?13,
                    usage_script = ?14,
                    meta = ?15,
                    updated_at = ?16
                WHERE id = ?17
                  AND (name IS NOT ?1 OR protocol IS NOT ?2 OR category IS NOT ?3
                       OR connection_config IS NOT ?4 OR website_url IS NOT ?5
                       OR created_at IS NOT ?6 OR sort_index IS NOT ?7
                       OR notes IS NOT ?8 OR icon IS NOT ?9 OR icon_color IS NOT ?10
                       OR billing_multiplier IS NOT ?11 OR limit_daily_usd IS NOT ?12
                       OR limit_monthly_usd IS NOT ?13 OR usage_script IS NOT ?14
                       OR meta IS NOT ?15)",
                params![
                    unified.name,
                    unified.protocol.as_str(),
                    unified.category,
                    conn_json,
                    unified.website_url,
                    unified.created_at,
                    unified.sort_index,
                    unified.notes,
                    unified.icon,
                    unified.icon_color,
                    billing,
                    unified.limit_daily_usd,
                    unified.limit_monthly_usd,
                    usage_script_json,
                    meta_json,
                    unified.updated_at,
                    unified.id,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        } else {
            tx.execute(
                "INSERT INTO providers (
                    id, name, protocol, category, connection_config, website_url,
                    created_at, sort_index, notes, icon, icon_color,
                    billing_multiplier, limit_daily_usd, limit_monthly_usd,
                    usage_script, meta, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                params![
                    unified.id,
                    unified.name,
                    unified.protocol.as_str(),
                    unified.category,
                    conn_json,
                    unified.website_url,
                    unified.created_at,
                    unified.sort_index,
                    unified.notes,
                    unified.icon,
                    unified.icon_color,
                    billing,
                    unified.limit_daily_usd,
                    unified.limit_monthly_usd,
                    usage_script_json,
                    meta_json,
                    unified.updated_at,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

            for (url, ep) in &unified.endpoints {
                tx.execute(
                    "INSERT INTO provider_endpoints (provider_id, url, added_at) VALUES (?1, ?2, ?3)",
                    params![unified.id, url, ep.added_at],
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }

        // UPSERT 该 Agent 的绑定行（保留已有的 is_current / in_failover_queue，并抑制无差异更新）。
        let existing_binding: Option<(bool, bool, String, String)> = tx
            .query_row(
                "SELECT is_current, in_failover_queue, app_config, app_meta
                 FROM provider_app_bindings
                 WHERE provider_id = ?1 AND app_type = ?2",
                params![binding.provider_id, app_type],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut app_cfg_json = serde_json::to_string(&binding.app_config)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_config: {e}")))?;
        let mut app_meta_json = serde_json::to_string(&binding.app_meta)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_meta: {e}")))?;

        if let Some((is_current, in_failover_queue, stored_cfg, stored_meta)) = existing_binding {
            app_cfg_json = preserve_equivalent_json(app_cfg_json, &stored_cfg);
            app_meta_json = preserve_equivalent_json(app_meta_json, &stored_meta);
            tx.execute(
                "UPDATE provider_app_bindings SET
                    is_current = ?1,
                    in_failover_queue = ?2,
                    sort_index = ?3,
                    enabled_in_live = ?4,
                    provider_key = ?5,
                    app_config = ?6,
                    app_meta = ?7
                 WHERE provider_id = ?8 AND app_type = ?9
                   AND (is_current IS NOT ?1 OR in_failover_queue IS NOT ?2
                        OR sort_index IS NOT ?3 OR enabled_in_live IS NOT ?4
                        OR provider_key IS NOT ?5 OR app_config IS NOT ?6
                        OR app_meta IS NOT ?7)",
                params![
                    is_current,
                    in_failover_queue,
                    binding.sort_index,
                    binding.enabled_in_live,
                    binding.provider_key,
                    app_cfg_json,
                    app_meta_json,
                    binding.provider_id,
                    app_type,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        } else {
            tx.execute(
                "INSERT INTO provider_app_bindings (
                    provider_id, app_type, is_current, in_failover_queue,
                    sort_index, enabled_in_live, provider_key, app_config, app_meta
                ) VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    binding.provider_id,
                    app_type,
                    binding.in_failover_queue,
                    binding.sort_index,
                    binding.enabled_in_live,
                    binding.provider_key,
                    app_cfg_json,
                    app_meta_json,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }

        if let Some(changes) = changes {
            apply_endpoint_changes_on_tx(&tx, &unified.id, changes)?;
        }
        if let Some(profile) = stale_profile {
            Self::mark_current_profile_stale_on_conn(&tx, app_type.as_str(), profile)?;
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn delete_provider(&self, app_type: &AppType, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        if matches!(app_type, AppType::OpenCode) {
            let deleted_omo = conn
                .execute("DELETE FROM omo_presets WHERE id = ?1", params![id])
                .map_err(|e| AppError::Database(e.to_string()))?;
            if deleted_omo > 0 {
                return Ok(());
            }
        }
        conn.execute("DELETE FROM providers WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn set_current_provider(&self, app_type: &AppType, id: &str) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;

        tx.execute(
            "UPDATE provider_app_bindings SET is_current = 0 WHERE app_type = ?1",
            params![app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if exists {
            tx.execute(
                "INSERT INTO provider_app_bindings (provider_id, app_type, is_current)
                 VALUES (?1, ?2, 1)
                 ON CONFLICT(provider_id, app_type) DO UPDATE SET is_current = 1",
                params![id, app_type],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }

        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn update_provider_settings_config(
        &self,
        app_type: &AppType,
        provider_id: &str,
        settings_config: &serde_json::Value,
    ) -> Result<(), AppError> {
        let Some(mut provider) = self.get_provider_by_id(provider_id, app_type)? else {
            return Ok(());
        };
        provider.settings_config = settings_config.clone();
        self.save_provider(app_type, &provider)
    }

    pub fn add_custom_endpoint(
        &self,
        _app_type: &AppType,
        provider_id: &str,
        url: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let added_at = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "INSERT INTO provider_endpoints (provider_id, url, added_at)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                 SELECT 1 FROM provider_endpoints WHERE provider_id = ?1 AND url = ?2
             )",
            params![provider_id, url, added_at],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn remove_custom_endpoint(
        &self,
        _app_type: &AppType,
        provider_id: &str,
        url: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM provider_endpoints WHERE provider_id = ?1 AND url = ?2",
            params![provider_id, url],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    // ─── OMO / OMO-Slim 独立编排预设 DAO ────────────────────────────

    pub fn set_omo_provider_current(
        &self,
        app_type: &AppType,
        provider_id: &str,
        category: &str,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;
        tx.execute(
            "UPDATE omo_presets SET is_current = 0 WHERE category = ?1",
            params![category],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        let opposite = match category {
            "omo" => Some("omo-slim"),
            "omo-slim" => Some("omo"),
            _ => None,
        };
        if let Some(opp) = opposite {
            tx.execute(
                "UPDATE omo_presets SET is_current = 0 WHERE category = ?1",
                params![opp],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        let updated = tx
            .execute(
                "UPDATE omo_presets SET is_current = 1 WHERE id = ?1 AND category = ?2",
                params![provider_id, category],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if updated != 1 {
            return Err(AppError::Database(format!(
                "Failed to set {category} provider current: provider '{provider_id}' not found in app '{app_type}'"
            )));
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn is_omo_provider_current(
        &self,
        _app_type: &AppType,
        provider_id: &str,
        category: &str,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        match conn.query_row(
            "SELECT is_current FROM omo_presets WHERE id = ?1 AND category = ?2",
            params![provider_id, category],
            |row| row.get(0),
        ) {
            Ok(is_current) => Ok(is_current),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(false),
            Err(e) => Err(AppError::Database(e.to_string())),
        }
    }

    pub fn clear_omo_provider_current(
        &self,
        _app_type: &AppType,
        provider_id: &str,
        category: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE omo_presets SET is_current = 0 WHERE id = ?1 AND category = ?2",
            params![provider_id, category],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn clear_omo_category_current(
        &self,
        _app_type: &AppType,
        category: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE omo_presets SET is_current = 0 WHERE category = ?1",
            params![category],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    pub fn get_current_omo_provider(
        &self,
        _app_type: &AppType,
        category: &str,
    ) -> Result<Option<Provider>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT id, category, name, settings_config, notes, created_at, sort_index, meta
             FROM omo_presets WHERE category = ?1 AND is_current = 1 LIMIT 1",
            params![category],
            row_to_omo_provider,
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn is_providers_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let exists: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM providers)", [], |row| {
                row.get(0)
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(!exists)
    }

    pub fn get_provider_ids(&self, app_type: &AppType) -> Result<HashSet<String>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare("SELECT provider_id FROM provider_app_bindings WHERE app_type = ?1")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map(params![app_type], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut ids = HashSet::new();
        for row in rows {
            ids.insert(row.map_err(|e| AppError::Database(e.to_string()))?);
        }
        if matches!(app_type, AppType::OpenCode) {
            let mut omo_stmt = conn
                .prepare("SELECT id FROM omo_presets")
                .map_err(|e| AppError::Database(e.to_string()))?;
            let omo_rows = omo_stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| AppError::Database(e.to_string()))?;
            for row in omo_rows {
                ids.insert(row.map_err(|e| AppError::Database(e.to_string()))?);
            }
        }
        Ok(ids)
    }

    pub fn has_any_provider_for_app(&self, app_type: &AppType) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_app_bindings WHERE app_type = ?1)",
                params![app_type],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(exists)
    }
}

fn apply_endpoint_changes_on_tx(
    tx: &rusqlite::Transaction<'_>,
    provider_id: &str,
    changes: &EndpointChanges,
) -> Result<(), AppError> {
    for url in &changes.remove {
        tx.execute(
            "DELETE FROM provider_endpoints WHERE provider_id = ?1 AND url = ?2",
            params![provider_id, url],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    }
    let added_at = chrono::Utc::now().timestamp_millis();
    for url in &changes.add {
        tx.execute(
            "INSERT INTO provider_endpoints (provider_id, url, added_at)
             SELECT ?1, ?2, ?3 WHERE NOT EXISTS (
                 SELECT 1 FROM provider_endpoints WHERE provider_id = ?1 AND url = ?2
             )",
            params![provider_id, url, added_at],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    }
    Ok(())
}
