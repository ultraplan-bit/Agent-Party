//! 统一供应商库 + Agent 绑定 + OMO 预设的数据访问层。

use super::{Rows, UnreadableEntry};
use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::provider::adapter::{compile_for_app_mode, decompose_for_app};
use crate::provider::{
    EndpointChanges, Provider, ProviderAgentInstance, ProviderApiInterface, ProviderAppBinding,
    ProviderConnectionMode, ProviderMeta, ProviderProtocol, ProviderReference, UnifiedConnection,
    UnifiedProvider, UsageScript,
};
use crate::settings::CustomEndpoint;
use indexmap::IndexMap;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
#[path = "providers_tests.rs"]
mod tests;

const UNIFIED_SELECT: &str = "SELECT id, name, protocol, category, connection_config, website_url, created_at, sort_index, notes, icon, icon_color, billing_multiplier, limit_daily_usd, limit_monthly_usd, usage_script, additional_interfaces, meta, updated_at FROM providers";

const BINDING_SELECT: &str = "SELECT provider_id, app_type, is_current, in_failover_queue, sort_index, enabled_in_live, provider_key, app_config, app_meta, direct_instance_config, cpa_route_instance_config FROM provider_app_bindings";

fn is_omo_category(category: Option<&str>) -> bool {
    matches!(category, Some("omo" | "omo-slim"))
}

const CPA_GATEWAY_PROVIDER_SETTING_PREFIX: &str = "cpa_gateway_provider:";

fn is_cpa_gateway_provider_id(id: &str) -> bool {
    id == crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID
}

fn cpa_gateway_provider_setting_key(app_type: &AppType) -> String {
    format!("{CPA_GATEWAY_PROVIDER_SETTING_PREFIX}{}", app_type.as_str())
}

/// 托管 `cpa-gateway` 按 Agent 独立存放，不进入统一供应商库：
/// 每个 Agent 使用自己的 CPA client key 与原生格式，跨 Agent 共享同一条统一库记录
/// 会把密钥/配置互相覆盖，也会让其他 Agent 的直连列表出现这个托管条目。
fn load_managed_cpa_gateway_provider_row(
    conn: &Connection,
    app_type: &AppType,
) -> Result<Option<Result<Provider, UnreadableEntry>>, AppError> {
    if app_type.spec().route_mode {
        return Ok(None);
    }
    let key = cpa_gateway_provider_setting_key(app_type);
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::Database(e.to_string()))?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    match serde_json::from_str::<Provider>(&raw) {
        Ok(provider) => Ok(Some(Ok(provider))),
        Err(error) => Ok(Some(Err(UnreadableEntry {
            id: crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID.to_string(),
            name: "CPA Gateway".to_string(),
            error: format!("托管 CPA 网关供应商配置无法解析，已保持原样未改动: {error}"),
        }))),
    }
}

pub(super) fn managed_cpa_gateway_provider_exists(
    conn: &Connection,
    app_type: &AppType,
) -> Result<bool, AppError> {
    if app_type.spec().route_mode {
        return Ok(false);
    }
    let key = cpa_gateway_provider_setting_key(app_type);
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM settings WHERE key = ?1)",
        params![key],
        |row| row.get(0),
    )
    .map_err(|e| AppError::Database(e.to_string()))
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
    let additional_interfaces: Vec<ProviderApiInterface> = super::json_column(row, 15, &entry)?;
    let meta: ProviderMeta = super::json_column(row, 16, &entry)?;
    let billing_raw: Option<String> = row.get(11)?;
    let billing_multiplier = billing_raw.filter(|v| !v.is_empty() && v != "1.0");

    Ok(UnifiedProvider {
        id,
        name: row.get(1)?,
        protocol,
        category: row.get(3)?,
        connection,
        additional_interfaces,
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
        updated_at: row.get(17)?,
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
        direct_instance: super::json_column::<Option<ProviderAgentInstance>>(row, 9, &entry)?,
        cpa_route_instance: super::json_column::<Option<ProviderAgentInstance>>(row, 10, &entry)?,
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

fn visible_in_app_view(unified: &UnifiedProvider, app_type: &AppType, has_binding: bool) -> bool {
    // 托管 CPA 网关条目由各 Agent 独立维护，不属于统一供应商库，也不对其他 Agent 可见。
    if is_cpa_gateway_provider_id(&unified.id) {
        return false;
    }
    if let Some(owner) = unified.connection.official_app.as_deref() {
        return has_binding && owner == app_type.as_str();
    }
    // Unified catalog records are only exposed through an Agent-owned binding.
    // Compatibility determines whether an interface can be imported, while the
    // binding determines which Agent owns the resulting instance.
    has_binding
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
                    if !is_cpa_gateway_provider_id(&p.id) {
                        readable.insert(p.id.clone(), p);
                    }
                }
                Err(entry) => {
                    if !is_cpa_gateway_provider_id(&entry.id) {
                        unreadable.push(entry);
                    }
                }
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
        if is_cpa_gateway_provider_id(id) {
            return Ok(None);
        }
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
        if is_cpa_gateway_provider_id(id) {
            return Ok(false);
        }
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
        if is_cpa_gateway_provider_id(&provider.id) {
            return Err(AppError::InvalidInput(
                "CPA 网关托管供应商按 Agent 独立维护，不能写入统一供应商库".into(),
            ));
        }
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
        let additional_interfaces_json = serde_json::to_string(&provider.additional_interfaces)
            .map_err(|e| {
                AppError::Database(format!("Failed to serialize additional_interfaces: {e}"))
            })?;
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
                    additional_interfaces = ?15,
                    meta = ?16,
                    updated_at = ?17
                WHERE id = ?18
                  AND (name IS NOT ?1 OR protocol IS NOT ?2 OR category IS NOT ?3
                       OR connection_config IS NOT ?4 OR website_url IS NOT ?5
                       OR created_at IS NOT ?6 OR sort_index IS NOT ?7
                       OR notes IS NOT ?8 OR icon IS NOT ?9 OR icon_color IS NOT ?10
                       OR billing_multiplier IS NOT ?11 OR limit_daily_usd IS NOT ?12
                       OR limit_monthly_usd IS NOT ?13 OR usage_script IS NOT ?14
                       OR additional_interfaces IS NOT ?15 OR meta IS NOT ?16)",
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
                    additional_interfaces_json,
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
                    usage_script, additional_interfaces, meta, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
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
                    additional_interfaces_json,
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
        if is_cpa_gateway_provider_id(id) {
            return Ok(false);
        }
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
        if is_cpa_gateway_provider_id(provider_id) {
            return Ok(None);
        }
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
        if is_cpa_gateway_provider_id(provider_id) {
            return Ok(Vec::new());
        }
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
        if is_cpa_gateway_provider_id(&binding.provider_id) {
            return Err(AppError::InvalidInput(
                "CPA 网关托管供应商按 Agent 独立维护，不能通过统一供应商绑定写入".into(),
            ));
        }
        let conn = lock_conn!(self.conn);
        let app_config_json = serde_json::to_string(&binding.app_config)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_config: {e}")))?;
        let mut meta = binding.app_meta.clone();
        meta.custom_endpoints.clear();
        let app_meta_json = serde_json::to_string(&meta)
            .map_err(|e| AppError::Database(format!("Failed to serialize app_meta: {e}")))?;
        let direct_instance_json = serde_json::to_string(&binding.direct_instance)
            .map_err(|e| AppError::Database(format!("Failed to serialize direct instance: {e}")))?;
        let cpa_route_instance_json =
            serde_json::to_string(&binding.cpa_route_instance).map_err(|e| {
                AppError::Database(format!("Failed to serialize CPA route instance: {e}"))
            })?;

        conn.execute(
            "INSERT INTO provider_app_bindings (
                provider_id, app_type, is_current, in_failover_queue,
                sort_index, enabled_in_live, provider_key, app_config, app_meta,
                direct_instance_config, cpa_route_instance_config
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(provider_id, app_type) DO UPDATE SET
                is_current = excluded.is_current,
                in_failover_queue = excluded.in_failover_queue,
                sort_index = excluded.sort_index,
                enabled_in_live = excluded.enabled_in_live,
                provider_key = excluded.provider_key,
                app_config = excluded.app_config,
                app_meta = excluded.app_meta,
                direct_instance_config = excluded.direct_instance_config,
                cpa_route_instance_config = excluded.cpa_route_instance_config",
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
                direct_instance_json,
                cpa_route_instance_json,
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
        if is_cpa_gateway_provider_id(provider_id) {
            return Ok(());
        }
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM provider_app_bindings WHERE provider_id = ?1 AND app_type = ?2",
            params![provider_id, app_type],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 全域引用检查：返回所有正在引用该统一供应商的 Agent 实际运行态、
    /// Additive 分发绑定、全局方案和项目方案。
    pub fn find_provider_references(
        &self,
        provider_id: &str,
    ) -> Result<Vec<ProviderReference>, AppError> {
        if is_cpa_gateway_provider_id(provider_id) {
            return Ok(Vec::new());
        }
        let mut refs = Vec::new();
        // 1. 检查所有 Agent 的实际运行态引用：
        //    - 处于 CPA 网关 / 路由模式时只检查当前 proxy_route（闲置的直连指针不再阻断删除）；
        //    - 处于直连模式时检查有效直连指针。
        for app in AppType::ALL {
            if matches!(app, AppType::Agy) || app.spec().additive {
                continue;
            }
            if app.spec().route_mode {
                let state = crate::mode::current::mode_state(&app);
                if state.is_proxy() {
                    if state.routes_to(provider_id) {
                        refs.push(ProviderReference {
                            kind: "proxy_route".into(),
                            scope: app.as_str().into(),
                            label: app.as_str().into(),
                        });
                    }
                    continue;
                }
            }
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
        }

        // 2. 检查 Additive 应用的 live 分发绑定（非 Additive 应用不检查；CPA 已原生接管故障转移）
        for binding in self.get_all_provider_bindings(provider_id)? {
            let app = binding.app_type.parse::<AppType>().ok();
            if app.as_ref().is_some_and(|app| app.spec().additive) && binding.enabled_in_live {
                refs.push(ProviderReference {
                    kind: "additive_live".into(),
                    scope: binding.app_type.clone(),
                    label: binding.app_type.clone(),
                });
            }
            if app.as_ref().is_some_and(|app| !app.spec().route_mode) {
                if let Some(instance) = binding.cpa_route_instance.as_ref() {
                    refs.push(ProviderReference {
                        kind: "cpa_route_group".into(),
                        scope: binding.app_type.clone(),
                        label: format!("{} ({})", binding.app_type, instance.interface_id),
                    });
                }
            }
        }

        // 3. 检查所有全局方案与项目方案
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
        }

        Ok(refs)
    }

    // ─── 按 Agent 视角的编译/转译兼容 DAO ────────────────────────────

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
        self.read_provider_mode(app_type, id, ProviderConnectionMode::Direct, true)
    }

    pub fn read_provider_for_mode(
        &self,
        app_type: &AppType,
        id: &str,
        mode: ProviderConnectionMode,
    ) -> Result<Option<Result<Provider, UnreadableEntry>>, AppError> {
        self.read_provider_mode(app_type, id, mode, false)
    }

    fn read_provider_mode(
        &self,
        app_type: &AppType,
        id: &str,
        mode: ProviderConnectionMode,
        allow_unbound_direct: bool,
    ) -> Result<Option<Result<Provider, UnreadableEntry>>, AppError> {
        let conn = lock_conn!(self.conn);
        if is_cpa_gateway_provider_id(id) {
            return load_managed_cpa_gateway_provider_row(&conn, app_type);
        }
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

        if !visible_in_app_view(&unified, app_type, binding.is_some())
            && !(allow_unbound_direct
                && mode == ProviderConnectionMode::Direct
                && binding.is_none()
                && unified.connection.official_app.is_none())
        {
            return Ok(None);
        }

        let mut filter = HashSet::new();
        filter.insert(unified.id.clone());
        if let Some(eps) = load_endpoints_map(&conn, Some(&filter))?.remove(&unified.id) {
            unified.endpoints = eps;
        }
        Ok(Some(Ok(compile_for_app_mode(
            &unified,
            app_type,
            binding.as_ref(),
            mode,
        ))))
    }

    pub fn provider_exists(&self, id: &str, app_type: &AppType) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        if is_cpa_gateway_provider_id(id) {
            return managed_cpa_gateway_provider_exists(&conn, app_type);
        }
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
        let connection_mode = if app_type.spec().route_mode
            && crate::mode::current::mode_state(app_type).is_proxy()
        {
            ProviderConnectionMode::CpaRoute
        } else {
            ProviderConnectionMode::Direct
        };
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
                    if !failover_only && !is_cpa_gateway_provider_id(&entry.id) {
                        unreadable.push(entry);
                    }
                    continue;
                }
            };
            // 托管 `cpa-gateway` 只按 Agent 从独立记录读取，统一库里的同 id 条目不对任何 Agent 展示。
            if is_cpa_gateway_provider_id(&unified.id) {
                continue;
            }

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
            let compiled = compile_for_app_mode(&unified, app_type, binding, connection_mode);
            let sort_key = binding.and_then(|b| b.sort_index).or(unified.sort_index);
            items.push((sort_key, unified.created_at, unified.id.clone(), compiled));
        }

        if !failover_only {
            match load_managed_cpa_gateway_provider_row(&conn, app_type)? {
                Some(Ok(provider)) => items.push((
                    provider.sort_index,
                    provider.created_at,
                    provider.id.clone(),
                    provider,
                )),
                Some(Err(entry)) => unreadable.push(entry),
                None => {}
            }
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
             WHERE app_type = ?1 AND is_current = 1 AND provider_id <> ?2 LIMIT 1",
            params![app_type, crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID],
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

    pub fn get_provider_by_id_for_mode(
        &self,
        id: &str,
        app_type: &AppType,
        mode: ProviderConnectionMode,
    ) -> Result<Option<Provider>, AppError> {
        match self.read_provider_for_mode(app_type, id, mode)? {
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
            if is_cpa_gateway_provider_id(id) {
                let key = cpa_gateway_provider_setting_key(app_type);
                let raw: Option<String> = tx
                    .query_row(
                        "SELECT value FROM settings WHERE key = ?1",
                        params![key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| AppError::Database(e.to_string()))?;
                if let Some(raw) = raw {
                    if let Ok(mut managed) = serde_json::from_str::<Provider>(&raw) {
                        managed.sort_index = Some(*sort_index);
                        let encoded = serde_json::to_string(&managed).map_err(|e| {
                            AppError::Database(format!("序列化托管 CPA 网关配置失败: {e}"))
                        })?;
                        tx.execute(
                            "UPDATE settings SET value = ?1 WHERE key = ?2",
                            params![encoded, key],
                        )
                        .map_err(|e| AppError::Database(e.to_string()))?;
                    }
                }
                continue;
            }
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

        if is_cpa_gateway_provider_id(&provider.id) {
            if app_type.spec().route_mode {
                return Err(AppError::InvalidInput(format!(
                    "{} 使用原生 CPA 路由模式，不支持保存托管 cpa-gateway 供应商",
                    app_type.as_str()
                )));
            }
            let key = cpa_gateway_provider_setting_key(app_type);
            let raw = serde_json::to_string(provider)
                .map_err(|e| AppError::Database(format!("序列化托管 CPA 网关配置失败: {e}")))?;
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value
                 WHERE settings.value IS NOT excluded.value",
                params![key, raw],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
            return Ok(());
        }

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

        let (mut unified, binding) = decompose_for_app(app_type, provider);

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

        // Per-app provider forms do not edit `cpa_pool`; preserve any existing CPA pool
        // configuration stored on the unified provider row instead of overwriting it with None.
        if unified.connection.cpa_pool.is_none() {
            if let Some((stored_conn, _)) = existing_unified.as_ref() {
                if let Ok(prev_conn) = serde_json::from_str::<UnifiedConnection>(stored_conn) {
                    unified.connection.cpa_pool = prev_conn.cpa_pool;
                }
            }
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
        let direct_instance_json = serde_json::to_string(&binding.direct_instance)
            .map_err(|e| AppError::Database(format!("Failed to serialize direct instance: {e}")))?;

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
                    app_meta = ?7,
                    direct_instance_config = ?8
                 WHERE provider_id = ?9 AND app_type = ?10
                   AND (is_current IS NOT ?1 OR in_failover_queue IS NOT ?2
                        OR sort_index IS NOT ?3 OR enabled_in_live IS NOT ?4
                        OR provider_key IS NOT ?5 OR app_config IS NOT ?6
                        OR app_meta IS NOT ?7 OR direct_instance_config IS NOT ?8)",
                params![
                    is_current,
                    in_failover_queue,
                    binding.sort_index,
                    binding.enabled_in_live,
                    binding.provider_key,
                    app_cfg_json,
                    app_meta_json,
                    direct_instance_json,
                    binding.provider_id,
                    app_type,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        } else {
            tx.execute(
                "INSERT INTO provider_app_bindings (
                    provider_id, app_type, is_current, in_failover_queue,
                    sort_index, enabled_in_live, provider_key, app_config, app_meta,
                    direct_instance_config, cpa_route_instance_config
                ) VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'null')",
                params![
                    binding.provider_id,
                    app_type,
                    binding.in_failover_queue,
                    binding.sort_index,
                    binding.enabled_in_live,
                    binding.provider_key,
                    app_cfg_json,
                    app_meta_json,
                    direct_instance_json,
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
        if is_cpa_gateway_provider_id(id) {
            let key = cpa_gateway_provider_setting_key(app_type);
            conn.execute("DELETE FROM settings WHERE key = ?1", params![key])
                .map_err(|e| AppError::Database(e.to_string()))?;
            return Ok(());
        }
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

        if !is_cpa_gateway_provider_id(id) {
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
        }

        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 清除指定 Agent 的 `is_current` 绑定指针；若传入 `expected_id`，仅当该供应商为当前时才清除。
    pub fn clear_current_provider(
        &self,
        app_type: &AppType,
        expected_id: Option<&str>,
    ) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let affected = match expected_id {
            Some(id) => conn
                .execute(
                    "UPDATE provider_app_bindings SET is_current = 0
                     WHERE app_type = ?1 AND provider_id = ?2 AND is_current = 1",
                    params![app_type, id],
                )
                .map_err(|e| AppError::Database(e.to_string()))?,
            None => conn
                .execute(
                    "UPDATE provider_app_bindings SET is_current = 0
                     WHERE app_type = ?1 AND is_current = 1",
                    params![app_type],
                )
                .map_err(|e| AppError::Database(e.to_string()))?,
        };
        Ok(affected > 0)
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
        if is_cpa_gateway_provider_id(provider_id) {
            return Err(AppError::InvalidInput(
                "CPA 网关托管供应商不支持自定义备用端点".into(),
            ));
        }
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
        if is_cpa_gateway_provider_id(provider_id) {
            return Ok(());
        }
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
        let has_managed = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM settings WHERE key GLOB ?1)",
                params![format!("{CPA_GATEWAY_PROVIDER_SETTING_PREFIX}*")],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if has_managed {
            return Ok(false);
        }
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM providers WHERE id <> ?1)",
                params![crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID],
                |row| row.get(0),
            )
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
            let id = row.map_err(|e| AppError::Database(e.to_string()))?;
            if !is_cpa_gateway_provider_id(&id) {
                ids.insert(id);
            }
        }
        if managed_cpa_gateway_provider_exists(&conn, app_type)? {
            ids.insert(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID.to_string());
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
        if managed_cpa_gateway_provider_exists(&conn, app_type)? {
            return Ok(true);
        }
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM provider_app_bindings
                 WHERE app_type = ?1 AND provider_id <> ?2)",
                params![app_type, crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID],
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
