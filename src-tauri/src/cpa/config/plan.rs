//! 路由、故障转移、聚合与通用网关计划的显式构建（支持 API Key 与托管 OAuth 账号）。

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::connection::connection;
use super::models::{
    check_model, codex_models, credential_index, model_snapshot, oauth_model_snapshot,
    oauth_placeholder_index, route_models, validate_usage_targets,
};
use super::validation::check_app;
use super::{CpaPlan, RequestProvider};
use crate::app_config::AppType;
use crate::cpa::oauth::{detect_oauth_target, project_oauth_credential};
use crate::cpa::policy::{resolve_provider_proxy_url, CpaRoutingPolicy, CpaRoutingStrategy};
use crate::mode::stack::{self, Member};
use crate::provider::Provider;
use crate::proxy::model_mapper::{strip_one_m_suffix_for_upstream, ModelMapping};
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;

type StackEntry<'a> = (&'a Provider, Vec<(String, String)>);

fn effective_priority(
    failover: bool,
    strategy: CpaRoutingStrategy,
    index: usize,
) -> Result<i64, String> {
    if !failover || strategy == CpaRoutingStrategy::RoundRobin {
        return Ok(1000);
    }
    1000i64
        .checked_sub(i64::try_from(index).map_err(|_| "CPA: too many providers")?)
        .ok_or_else(|| "CPA: too many providers".to_string())
}

fn failover_mappings_for_fallback(
    app: &AppType,
    provider: &Provider,
    primary_models: &[(String, String)],
) -> Result<Vec<(String, String)>, String> {
    let own_models = route_models(app, provider)?;
    if primary_models.is_empty() {
        return Ok(own_models);
    }
    primary_models
        .iter()
        .map(|(_, alias)| {
            let upstream = if matches!(app, AppType::Claude) {
                ModelMapping::from_provider(provider).map_model(alias)
            } else if app == &AppType::Codex {
                crate::proxy::model_mapper::map_codex_failover_model(
                    json!({"model": alias}),
                    provider,
                )["model"]
                    .as_str()
                    .unwrap_or(alias)
                    .to_string()
            } else {
                own_models
                    .iter()
                    .find(|(_, own_alias)| own_alias == alias)
                    .or_else(|| own_models.first())
                    .map(|(model, _)| model.clone())
                    .ok_or("CPA: fallback provider has no model mapping")?
            };
            Ok((upstream, alias.clone()))
        })
        .collect()
}

fn stack_mappings_for_member(
    app: &AppType,
    default_provider_id: &str,
    member: &Member,
) -> Result<Vec<(String, String)>, String> {
    let mut mappings = if member.provider.id == default_provider_id {
        route_models(app, &member.provider)?
    } else {
        Vec::new()
    };
    match app {
        AppType::Claude => mappings.extend(
            stack::claude_models(&member.key, &member.provider)
                .into_iter()
                .map(|model| (model.upstream, model.id)),
        ),
        AppType::Codex => {
            mappings.extend(codex_models(&member.provider)?.into_iter().map(|model| {
                let alias = stack::encode(app, &member.key, &model, false);
                (model, alias)
            }))
        }
        AppType::ClaudeDesktop => mappings.extend(
            stack::desktop_models(&member.key, &member.provider)
                .into_iter()
                .map(|model| (model.upstream, model.id)),
        ),
        _ => return Err("CPA: this Agent does not support aggregate model catalogs".into()),
    }
    Ok(mappings)
}

impl CpaPlan {
    /// A single selected provider, with the models explicitly declared in its row.
    pub fn route(app: &AppType, provider: &Provider) -> Result<Self, String> {
        let mappings = route_models(app, provider)?;
        Self::build(
            app,
            &[(provider, mappings)],
            false,
            0,
            CpaRoutingPolicy::default(),
        )
    }

    /// Register one previously unseen plain model against this plan's provider
    /// snapshots. Never reinterpret a missing aggregate ID as a plain model.
    /// Callers publish a new kernel before using the extended plan; existing
    /// requests retain the previous plan and its usage attribution snapshots.
    pub fn include_requested_model(&mut self, requested: &str) -> Result<bool, String> {
        if self.models.iter().any(|model| model.alias == requested) {
            return Ok(false);
        }
        check_model(requested)?;
        if requested.starts_with("ccs-") || requested.starts_with("claude-fable-ccs-") {
            return Err("CPA: the aggregate model is not present in the current plan".into());
        }
        if self.temporary_aliases.len() >= 128 {
            return Err(
                "CPA: too many temporary model aliases; select or save a declared model".into(),
            );
        }
        let mut additions = Vec::with_capacity(self.request_providers.len());
        let mut oauth_updates = Vec::new();
        let universal = self.namespace == "gateway";
        let prefixed = self.request_providers.iter().any(|entry| {
            entry.alias_prefix.as_deref().is_some_and(|prefix| {
                requested
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        });
        for (index, entry) in self.request_providers.iter().enumerate() {
            let provider = &entry.provider;
            let requested_upstream = match entry.alias_prefix.as_deref() {
                Some(prefix) => {
                    let Some(model) = requested.strip_prefix(&format!("{prefix}/")) else {
                        continue;
                    };
                    model
                }
                None if prefixed => continue,
                None => requested,
            };
            check_model(requested_upstream)?;
            let upstream = match entry.app {
                AppType::Claude => {
                    ModelMapping::from_provider(provider).map_model(requested_upstream)
                }
                AppType::Codex if !universal && index > 0 => {
                    crate::proxy::model_mapper::map_codex_failover_model(
                        json!({"model": requested_upstream}),
                        provider,
                    )["model"]
                        .as_str()
                        .unwrap_or(requested_upstream)
                        .to_string()
                }
                AppType::ClaudeDesktop => crate::claude_desktop_config::map_proxy_request_model(
                    json!({"model": requested_upstream}),
                    provider,
                )
                .map_err(|_| "CPA: the requested Desktop model has no configured route")?["model"]
                    .as_str()
                    .ok_or("CPA: Desktop model route is invalid")?
                    .to_string(),
                _ => requested_upstream.to_string(),
            };
            let upstream = strip_one_m_suffix_for_upstream(&upstream)
                .trim()
                .to_string();
            check_model(&upstream)?;

            if let Some(oauth_pos) = self
                .oauth_credentials
                .iter()
                .position(|spec| spec.provider_id == provider.id && spec.source_app == entry.app)
            {
                let spec = &self.oauth_credentials[oauth_pos];
                let protocol = spec.kind.protocol();
                let provider_key = if universal {
                    format!("{}:{}", entry.app.as_str(), provider.id)
                } else {
                    provider.id.clone()
                };
                let auth_index = self
                    .provider_auth_indices
                    .get(&provider_key)
                    .and_then(|list| list.first())
                    .cloned()
                    .unwrap_or_else(|| oauth_placeholder_index(protocol, &spec.file_name));
                additions.push(oauth_model_snapshot(
                    provider,
                    protocol,
                    auth_index,
                    upstream.clone(),
                    requested.to_string(),
                    universal.then(|| entry.app.as_str().to_string()),
                ));
                oauth_updates.push((oauth_pos, upstream, requested.to_string()));
            } else {
                let connection = connection(&entry.app, provider)?;
                let mut model = model_snapshot(
                    &entry.app,
                    provider,
                    &connection,
                    upstream,
                    requested.to_string(),
                );
                model.source_app = universal.then(|| entry.app.as_str().to_string());
                additions.push(model);
            }
        }
        if additions.is_empty() {
            return Err("CPA: the requested model has no published provider".into());
        }

        // Validate the complete extension before changing either public model
        // attribution or the secret configuration map.
        let mut next_groups = self.groups.clone();
        validate_usage_targets(&additions)?;
        for model in &additions {
            if model.is_oauth {
                continue;
            }
            let name = format!(
                "{}:{}",
                model.source_app.as_deref().unwrap_or(self.app.as_str()),
                model.provider_id
            );
            let group = next_groups[&model.protocol]
                .as_array_mut()
                .and_then(|groups| groups.iter_mut().find(|group| group["name"] == name))
                .ok_or("CPA: the requested model has no provider group")?;
            group["models"]
                .as_array_mut()
                .ok_or("CPA: invalid provider model list")?
                .push(
                    json!({"name": model.upstream_model, "alias": model.alias, "force-mapping": true}),
                );
        }
        for (oauth_pos, upstream, alias) in oauth_updates {
            let payload = &mut self.oauth_credentials[oauth_pos].payload;
            let aliases = payload
                .as_object_mut()
                .ok_or("CPA: invalid OAuth payload")?
                .entry("model_aliases".to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = aliases.as_array_mut() {
                arr.push(json!({
                    "name": upstream,
                    "alias": alias,
                    "fork": upstream != alias,
                    "force-mapping": true,
                }));
            }
        }
        self.groups = next_groups;
        self.models.extend(additions);
        self.temporary_aliases.insert(requested.to_string());
        Ok(true)
    }

    /// Synchronous route/failover builder (API Key providers only; preserved for existing tests).
    pub fn route_with_failover(
        app: &AppType,
        primary: &Provider,
        fallbacks: &[Provider],
        retries: u32,
    ) -> Result<Self, String> {
        let primary_models = route_models(app, primary)?;
        let mut entries = vec![(primary, primary_models.clone())];
        let mut ids = HashSet::from([primary.id.as_str()]);
        for provider in fallbacks {
            if !ids.insert(provider.id.as_str()) {
                return Err("CPA: duplicate provider in the failover queue".into());
            }
            let mappings = failover_mappings_for_fallback(app, provider, &primary_models)?;
            entries.push((provider, mappings));
        }
        Self::build(app, &entries, true, retries, CpaRoutingPolicy::default())
    }

    /// Async route/failover builder with routing policy & managed OAuth account support.
    pub(crate) async fn route_with_policy_and_oauth(
        app: &AppType,
        primary: &Provider,
        fallbacks: &[Provider],
        retries: u32,
        policy: CpaRoutingPolicy,
        codex_oauth: Option<&Arc<CodexOAuthManager>>,
    ) -> Result<Self, String> {
        let primary_models = route_models(app, primary)?;
        let mut entries = vec![(primary, primary_models.clone())];
        let mut ids = HashSet::from([primary.id.as_str()]);
        for provider in fallbacks {
            if !ids.insert(provider.id.as_str()) {
                return Err("CPA: duplicate provider in the failover queue".into());
            }
            let mappings = failover_mappings_for_fallback(app, provider, &primary_models)?;
            entries.push((provider, mappings));
        }
        Self::build_async(app, &entries, true, retries, policy, codex_oauth).await
    }

    /// Synchronous Stack builder (API Key providers only; preserved for existing tests).
    pub fn stack(
        app: &AppType,
        default_provider_id: &str,
        members: &[Member],
    ) -> Result<Self, String> {
        check_app(app)?;
        let entries = Self::collect_stack_entries(app, default_provider_id, members)?;
        let mut plan = Self::build(app, &entries, false, 0, CpaRoutingPolicy::default())?;
        plan.request_providers
            .retain(|entry| entry.provider.id == default_provider_id);
        Ok(plan)
    }

    /// Async Stack builder supporting both API key and managed OAuth members.
    pub(crate) async fn stack_with_oauth(
        app: &AppType,
        default_provider_id: &str,
        members: &[Member],
        codex_oauth: Option<&Arc<CodexOAuthManager>>,
    ) -> Result<Self, String> {
        check_app(app)?;
        let entries = Self::collect_stack_entries(app, default_provider_id, members)?;
        let mut plan = Self::build_async(
            app,
            &entries,
            false,
            0,
            CpaRoutingPolicy::default(),
            codex_oauth,
        )
        .await?;
        plan.request_providers
            .retain(|entry| entry.provider.id == default_provider_id);
        Ok(plan)
    }

    fn collect_stack_entries<'a>(
        app: &AppType,
        default_provider_id: &str,
        members: &'a [Member],
    ) -> Result<Vec<StackEntry<'a>>, String> {
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        let mut entries = Vec::with_capacity(members.len());
        for member in members {
            if !ids.insert(member.provider.id.as_str()) {
                return Err("CPA POC: duplicate Stack provider".into());
            }
            if member.key.is_empty()
                || member.key.len() > 24
                || member.key.contains("--")
                || !member
                    .key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || !keys.insert(member.key.as_str())
            {
                return Err("CPA POC: invalid or duplicate Stack key".into());
            }
            let mappings = stack_mappings_for_member(app, default_provider_id, member)?;
            entries.push((&member.provider, mappings));
        }
        if !ids.contains(default_provider_id) {
            return Err("CPA POC: the default provider must be a Stack member".into());
        }
        Ok(entries)
    }

    /// Build a cross-Agent Universal Local API Gateway plan reusing existing providers.
    pub(crate) async fn universal(
        entries: &[(AppType, Provider, Option<String>)],
        strategy: CpaRoutingStrategy,
        retries: u32,
        max_retry_interval: u32,
        codex_oauth: Option<&Arc<CodexOAuthManager>>,
    ) -> Result<Self, String> {
        if entries.is_empty() {
            return Err(
                "Universal Gateway has no published providers; select at least one in Settings → Local routing"
                    .into(),
            );
        }
        let mut models = Vec::new();
        let mut groups = Map::new();
        let mut oauth_credentials = Vec::new();
        let mut provider_auth_indices: HashMap<String, Vec<String>> = HashMap::new();
        let mut request_providers = Vec::with_capacity(entries.len());

        for (index, (source_app, provider, alias_prefix)) in entries.iter().enumerate() {
            check_app(source_app)?;
            let raw_mappings = route_models(source_app, provider)?;
            let mut normalized_mappings = Vec::new();
            let mut seen_aliases = HashSet::new();
            for (upstream, alias) in raw_mappings {
                let upstream = strip_one_m_suffix_for_upstream(&upstream)
                    .trim()
                    .to_string();
                let exposed_alias = match alias_prefix.as_deref() {
                    Some(prefix) => format!("{prefix}/{alias}"),
                    None => alias,
                };
                check_model(&upstream)?;
                check_model(&exposed_alias)?;
                if seen_aliases.insert(exposed_alias.clone()) {
                    normalized_mappings.push((upstream, exposed_alias));
                }
            }

            let priority = effective_priority(true, strategy, index)?;
            let scoped_provider_key = format!("{}:{}", source_app.as_str(), provider.id);

            if let Some(oauth_target) = detect_oauth_target(source_app, provider) {
                let proxy_url = resolve_provider_proxy_url(
                    provider
                        .meta
                        .as_ref()
                        .and_then(|meta| meta.proxy_url.as_deref()),
                    None,
                )?;
                let spec = project_oauth_credential(
                    source_app,
                    provider,
                    &oauth_target,
                    priority,
                    &proxy_url,
                    &normalized_mappings,
                    codex_oauth,
                )
                .await?;
                let protocol = spec.kind.protocol();
                let placeholder = oauth_placeholder_index(protocol, &spec.file_name);
                provider_auth_indices
                    .entry(scoped_provider_key)
                    .or_default()
                    .push(placeholder.clone());
                for (upstream, alias) in &normalized_mappings {
                    models.push(oauth_model_snapshot(
                        provider,
                        protocol,
                        placeholder.clone(),
                        upstream.clone(),
                        alias.clone(),
                        Some(source_app.as_str().to_string()),
                    ));
                }
                oauth_credentials.push(spec);
            } else {
                let conn = connection(source_app, provider)?;
                let auth_idx = credential_index(conn.protocol, &conn.base_url, &conn.api_key);
                provider_auth_indices
                    .entry(scoped_provider_key)
                    .or_default()
                    .push(auth_idx);

                let mut group_models = Vec::new();
                for (upstream, alias) in &normalized_mappings {
                    let mut snap = model_snapshot(
                        source_app,
                        provider,
                        &conn,
                        upstream.clone(),
                        alias.clone(),
                    );
                    snap.source_app = Some(source_app.as_str().to_string());
                    models.push(snap);
                    group_models
                        .push(json!({ "name": upstream, "alias": alias, "force-mapping": true }));
                }
                let mut key = json!({ "api-key": conn.api_key });
                if conn.protocol == "codex" {
                    key["disable-codex-cloaking"] = json!(true);
                }
                groups
                    .entry(conn.protocol.to_string())
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .expect("group array")
                    .push(json!({
                        "name": format!("{}:{}", source_app.as_str(), provider.id),
                        "base-url": conn.base_url,
                        "models": group_models,
                        "keys": [key],
                        "priority": priority,
                        "request-retry": retries,
                        "headers": conn.headers,
                        "proxy-url": conn.proxy_url,
                    }));
            }
            request_providers.push(RequestProvider {
                app: source_app.clone(),
                provider: provider.clone(),
                alias_prefix: alias_prefix.clone(),
            });
        }

        validate_usage_targets(&models)?;
        Ok(Self {
            app: AppType::Claude,
            namespace: "gateway".to_string(),
            models,
            request_retries: retries,
            max_retry_credentials: entries.len().max(1),
            routing_strategy: strategy,
            max_retry_interval,
            groups: Value::Object(groups),
            oauth_credentials,
            provider_auth_indices,
            request_providers,
            temporary_aliases: HashSet::new(),
        })
    }

    pub(super) fn build(
        app: &AppType,
        entries: &[(&Provider, Vec<(String, String)>)],
        failover: bool,
        retries: u32,
        policy: CpaRoutingPolicy,
    ) -> Result<Self, String> {
        check_app(app)?;
        let mut aliases = HashMap::<String, HashMap<String, String>>::new();
        let mut models = Vec::new();
        let mut groups = Map::new();
        let mut provider_auth_indices: HashMap<String, Vec<String>> = HashMap::new();

        for (index, (provider, mappings)) in entries.iter().enumerate() {
            let connection = connection(app, provider)?;
            let auth_idx = credential_index(
                connection.protocol,
                &connection.base_url,
                &connection.api_key,
            );
            provider_auth_indices
                .entry(provider.id.clone())
                .or_default()
                .push(auth_idx);

            let mut group_models = Vec::new();
            for (upstream, alias) in mappings {
                let upstream = strip_one_m_suffix_for_upstream(upstream).trim();
                check_model(upstream)?;
                check_model(alias)?;
                let owners = aliases.entry(alias.clone()).or_default();
                if let Some(previous) = owners.get(&provider.id) {
                    if previous != upstream {
                        return Err("CPA POC: a model alias resolves to multiple targets".into());
                    }
                    continue;
                }
                if !failover && !owners.is_empty() {
                    return Err("CPA: a Stack alias cannot resolve to multiple providers".into());
                }
                owners.insert(provider.id.clone(), upstream.to_string());
                models.push(model_snapshot(
                    app,
                    provider,
                    &connection,
                    upstream.to_string(),
                    alias.clone(),
                ));
                group_models
                    .push(json!({ "name": upstream, "alias": alias, "force-mapping": true }));
            }
            let mut key = json!({ "api-key": connection.api_key });
            if connection.protocol == "codex" {
                key["disable-codex-cloaking"] = json!(true);
            }
            let priority = effective_priority(failover, policy.strategy, index)?;
            groups
                .entry(connection.protocol.to_string())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .expect("group array")
                .push(json!({
                    "name": format!("{}:{}", app.as_str(), provider.id),
                    "base-url": connection.base_url,
                    "models": group_models,
                    "keys": [key],
                    "priority": priority,
                    "request-retry": retries,
                    "headers": connection.headers,
                    "proxy-url": connection.proxy_url,
                }));
        }
        validate_usage_targets(&models)?;
        Ok(Self {
            app: app.clone(),
            namespace: app.as_str().to_string(),
            models,
            request_retries: retries,
            max_retry_credentials: if failover { entries.len() } else { 1 },
            routing_strategy: policy.strategy,
            max_retry_interval: policy.max_retry_interval,
            groups: Value::Object(groups),
            oauth_credentials: Vec::new(),
            provider_auth_indices,
            request_providers: entries
                .iter()
                .map(|(provider, _)| RequestProvider {
                    app: app.clone(),
                    provider: (*provider).clone(),
                    alias_prefix: None,
                })
                .collect(),
            temporary_aliases: HashSet::new(),
        })
    }

    async fn build_async(
        app: &AppType,
        entries: &[(&Provider, Vec<(String, String)>)],
        failover: bool,
        retries: u32,
        policy: CpaRoutingPolicy,
        codex_oauth: Option<&Arc<CodexOAuthManager>>,
    ) -> Result<Self, String> {
        check_app(app)?;
        let mut aliases = HashMap::<String, HashMap<String, String>>::new();
        let mut models = Vec::new();
        let mut groups = Map::new();
        let mut oauth_credentials = Vec::new();
        let mut provider_auth_indices: HashMap<String, Vec<String>> = HashMap::new();

        for (index, (provider, mappings)) in entries.iter().enumerate() {
            let priority = effective_priority(failover, policy.strategy, index)?;
            let mut normalized = Vec::new();
            for (upstream, alias) in mappings {
                let upstream = strip_one_m_suffix_for_upstream(upstream).trim();
                check_model(upstream)?;
                check_model(alias)?;
                let owners = aliases.entry(alias.clone()).or_default();
                if let Some(previous) = owners.get(&provider.id) {
                    if previous != upstream {
                        return Err("CPA POC: a model alias resolves to multiple targets".into());
                    }
                    continue;
                }
                if !failover && !owners.is_empty() {
                    return Err("CPA: a Stack alias cannot resolve to multiple providers".into());
                }
                owners.insert(provider.id.clone(), upstream.to_string());
                normalized.push((upstream.to_string(), alias.clone()));
            }

            if let Some(oauth_target) = detect_oauth_target(app, provider) {
                let proxy_url = resolve_provider_proxy_url(
                    provider
                        .meta
                        .as_ref()
                        .and_then(|meta| meta.proxy_url.as_deref()),
                    None,
                )?;
                let spec = project_oauth_credential(
                    app,
                    provider,
                    &oauth_target,
                    priority,
                    &proxy_url,
                    &normalized,
                    codex_oauth,
                )
                .await?;
                let protocol = spec.kind.protocol();
                let placeholder = oauth_placeholder_index(protocol, &spec.file_name);
                provider_auth_indices
                    .entry(provider.id.clone())
                    .or_default()
                    .push(placeholder.clone());
                for (upstream, alias) in &normalized {
                    models.push(oauth_model_snapshot(
                        provider,
                        protocol,
                        placeholder.clone(),
                        upstream.clone(),
                        alias.clone(),
                        None,
                    ));
                }
                oauth_credentials.push(spec);
            } else {
                let connection = connection(app, provider)?;
                let auth_idx = credential_index(
                    connection.protocol,
                    &connection.base_url,
                    &connection.api_key,
                );
                provider_auth_indices
                    .entry(provider.id.clone())
                    .or_default()
                    .push(auth_idx);

                let mut group_models = Vec::new();
                for (upstream, alias) in &normalized {
                    models.push(model_snapshot(
                        app,
                        provider,
                        &connection,
                        upstream.clone(),
                        alias.clone(),
                    ));
                    group_models
                        .push(json!({ "name": upstream, "alias": alias, "force-mapping": true }));
                }
                let mut key = json!({ "api-key": connection.api_key });
                if connection.protocol == "codex" {
                    key["disable-codex-cloaking"] = json!(true);
                }
                groups
                    .entry(connection.protocol.to_string())
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .expect("group array")
                    .push(json!({
                        "name": format!("{}:{}", app.as_str(), provider.id),
                        "base-url": connection.base_url,
                        "models": group_models,
                        "keys": [key],
                        "priority": priority,
                        "request-retry": retries,
                        "headers": connection.headers,
                        "proxy-url": connection.proxy_url,
                    }));
            }
        }
        validate_usage_targets(&models)?;
        Ok(Self {
            app: app.clone(),
            namespace: app.as_str().to_string(),
            models,
            request_retries: retries,
            max_retry_credentials: if failover { entries.len() } else { 1 },
            routing_strategy: policy.strategy,
            max_retry_interval: policy.max_retry_interval,
            groups: Value::Object(groups),
            oauth_credentials,
            provider_auth_indices,
            request_providers: entries
                .iter()
                .map(|(provider, _)| RequestProvider {
                    app: app.clone(),
                    provider: (*provider).clone(),
                    alias_prefix: None,
                })
                .collect(),
            temporary_aliases: HashSet::new(),
        })
    }
}
