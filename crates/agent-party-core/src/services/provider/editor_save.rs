//! 编辑器预览和保存编排：划分连接字段与全局设置，并协调数据库和 live 写入。

use super::{
    agy_direct, claude_editor, codex_direct, codex_editor, connection_editor, copilot_direct,
    editor_toml, gemini_direct, gemini_editor, grok_direct, grok_editor, EditorSave,
    EditorSaveKind, EditorView,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{EndpointChanges, Provider, ProviderMeta};
use crate::store::AppState;
use serde_json::Value;

use super::ProviderService;

impl ProviderService {
    /// 供应商编辑器底部配置的显示内容（Claude Code、Codex、Gemini CLI、Grok Build）：切到
    /// 这个供应商之后配置文件会是什么样，以及行里不随切换生效的字段。`category` 用来认出
    /// 官方卡。
    pub fn editor_view(
        state: &AppState,
        app_type: AppType,
        settings_config: &Value,
        category: Option<&str>,
    ) -> Result<EditorView, AppError> {
        Self::editor_view_with_meta(state, app_type, settings_config, category, None, None)
    }

    /// Codex previews retain managed-provider identity. Explicit draft metadata,
    /// including an empty value, takes precedence over the stored card's metadata.
    pub fn editor_view_with_meta(
        state: &AppState,
        app_type: AppType,
        settings_config: &Value,
        category: Option<&str>,
        provider_id: Option<&str>,
        meta: Option<&ProviderMeta>,
    ) -> Result<EditorView, AppError> {
        match app_type {
            AppType::Claude => claude_editor::view(state, settings_config),
            AppType::Codex => {
                let stored_meta = match (meta, provider_id) {
                    (None, Some(id)) => state
                        .db
                        .get_provider_by_id(id, &AppType::Codex)?
                        .and_then(|provider| provider.meta),
                    _ => None,
                };
                codex_editor::view(
                    state,
                    settings_config,
                    category,
                    meta.or(stored_meta.as_ref()),
                )
            }
            AppType::Gemini => gemini_editor::view(state, settings_config, category),
            AppType::GrokBuild => grok_editor::view(state, settings_config, category),
            other => Err(AppError::InvalidInput(format!(
                "{} 的编辑器还不支持按关键字段显示",
                other.as_str()
            ))),
        }
    }

    /// 编辑已有供应商时给 [`Self::editor_view`] 的 `category`：按库里那一行，用切换时同一个
    /// 判断官方卡。Gemini 读取分类和官方预设标记，Codex
    /// 还认固定 id 和托管账号；只看 `category` 的话，这些卡预览里的登录方式和切换写的不同。
    /// 没有 `provider_id`（新增）或行不存在时原样用 `category`。
    pub fn editor_category(
        state: &AppState,
        app_type: &AppType,
        provider_id: Option<&str>,
        category: Option<String>,
    ) -> Result<Option<String>, AppError> {
        let Some(id) = provider_id else {
            return Ok(category);
        };
        let Some(row) = state.db.get_provider_by_id(id, app_type)? else {
            return Ok(category);
        };
        let official = match app_type {
            AppType::Codex => codex_direct::is_official(&row),
            AppType::Gemini => gemini_direct::is_official(&row),
            AppType::Agy => agy_direct::is_official(&row),
            AppType::Copilot => copilot_direct::is_official(&row),
            _ => false,
        };
        Ok(if official {
            Some("official".to_string())
        } else {
            category
        })
    }

    /// 从编辑器新增供应商。Claude Code、Codex、Gemini CLI、Grok Build 按关键字段拆开保存
    /// （见各自的 `*_editor`），其余应用和 `add` 一样。
    pub fn add_from_editor(
        state: &AppState,
        app_type: AppType,
        provider: Provider,
        add_to_live: bool,
        editor: Option<EditorSave>,
    ) -> Result<bool, AppError> {
        if editor.as_ref().is_some_and(|editor| editor.connection_only) {
            return connection_editor::save(state, app_type, provider, true, false, None);
        }
        match (app_type, editor) {
            (AppType::Claude, Some(editor)) => {
                Self::add_claude_from_editor(state, provider, editor)
            }
            (AppType::Codex, Some(editor)) => {
                Self::save_codex_from_editor(state, provider, editor, EditorSaveKind::Add)
            }
            (app_type @ (AppType::Gemini | AppType::GrokBuild), Some(editor)) => {
                Self::save_gemini_or_grok_from_editor(
                    state,
                    app_type,
                    provider,
                    editor,
                    EditorSaveKind::Add,
                )
            }
            (app_type, _) => Self::add(state, app_type, provider, add_to_live),
        }
    }

    /// 从编辑器保存供应商。Claude Code、Codex、Gemini CLI、Grok Build 按关键字段拆开保存
    /// （见各自的 `*_editor`），其余应用和 `update` 一样。
    pub fn update_from_editor(
        state: &AppState,
        app_type: AppType,
        original_id: Option<&str>,
        provider: Provider,
        editor: Option<EditorSave>,
    ) -> Result<bool, AppError> {
        Self::update_from_editor_with_endpoints(
            state,
            app_type,
            original_id,
            provider,
            editor,
            None,
        )
    }

    pub fn update_from_editor_with_endpoints(
        state: &AppState,
        app_type: AppType,
        original_id: Option<&str>,
        provider: Provider,
        editor: Option<EditorSave>,
        endpoint_changes: Option<EndpointChanges>,
    ) -> Result<bool, AppError> {
        if let Some(editor) = editor.as_ref().filter(|editor| editor.connection_only) {
            if original_id.is_some_and(|original| original != provider.id) {
                return Err(AppError::InvalidInput("供应商连接标识不可变更".into()));
            }
            return connection_editor::save(
                state,
                app_type,
                provider,
                false,
                editor.defer_live_sync,
                endpoint_changes,
            );
        }
        if endpoint_changes.is_some() {
            return Err(AppError::InvalidInput(
                "仅供应商连接编辑支持端点变更".into(),
            ));
        }
        match (app_type, editor) {
            (AppType::Claude, Some(editor))
                if original_id.is_none_or(|original| original == provider.id) =>
            {
                Self::update_claude_from_editor(state, provider, editor)
            }
            (AppType::Codex, Some(editor))
                if original_id.is_none_or(|original| original == provider.id) =>
            {
                Self::save_codex_from_editor(state, provider, editor, EditorSaveKind::Update)
            }
            (app_type @ (AppType::Gemini | AppType::GrokBuild), Some(editor))
                if original_id.is_none_or(|original| original == provider.id) =>
            {
                Self::save_gemini_or_grok_from_editor(
                    state,
                    app_type,
                    provider,
                    editor,
                    EditorSaveKind::Update,
                )
            }
            (app_type, _) => Self::update(state, app_type, original_id, provider),
        }
    }

    /// 从编辑器新增或保存 Codex 供应商：关键字段、独有字段存回行，其余改动作为全局设置
    /// 写进 live（三方比较）。直连模式下编辑当前供应商、或新增第一个供应商时，关键字段在
    /// 同一次写入里换进 live；代理模式下编辑路由那家，全局设置写完后按新行重写代理契约。
    fn save_codex_from_editor(
        state: &AppState,
        provider: Provider,
        editor: EditorSave,
        kind: EditorSaveKind,
    ) -> Result<bool, AppError> {
        let app_type = AppType::Codex;
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let mode = crate::mode::current::mode_state(&app_type);
        let existing = Self::provider_for_edit_mode(state, &app_type, &provider.id, &mode)?;
        let mut provider = provider;
        let plan = codex_editor::plan_save(
            existing.as_ref().map(|row| &row.settings_config),
            &provider.settings_config,
            &editor.base,
            &match (existing.as_ref(), editor.draft.as_ref()) {
                (Some(row), _) => codex_editor::Origin::row(&row.settings_config)?,
                (None, Some(draft)) => codex_editor::Origin::row(draft)?,
                (None, None) => codex_editor::Origin::Live(codex_editor::live_exclusive(state)?),
            },
            codex_direct::is_official(&provider),
            false,
            editor.on_conflict,
        )?;
        provider.settings_config = plan.row_settings.clone();
        Self::validate_provider_settings(&app_type, &provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        if kind == EditorSaveKind::Update && mode.is_proxy() {
            let previous = Self::save_cpa_route_binding(state, &app_type, &provider)?;
            let written = codex_editor::write_live(
                state.db.as_ref(),
                &plan.edits,
                codex_editor::KeyFields::None,
            )
            .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider));
            return Self::keep_cpa_route_binding_if_written(
                state,
                &app_type,
                &provider.id,
                previous,
                written,
            );
        }
        let key_fields = kind.writes_key_fields(state, &app_type, &mode, &provider.id)?;

        state.db.save_provider(&app_type, &provider)?;
        let written = if key_fields {
            codex_editor::write_live(
                state.db.as_ref(),
                &plan.edits,
                codex_editor::KeyFields::Direct {
                    prev: existing.as_ref(),
                    target: &provider,
                    set_pointer: kind == EditorSaveKind::Add,
                },
            )
        } else {
            codex_editor::write_live(
                state.db.as_ref(),
                &plan.edits,
                codex_editor::KeyFields::None,
            )
            .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider))
        };
        Self::keep_row_if_written(state, &app_type, &provider.id, existing.as_ref(), written)
    }

    /// 从编辑器新增或保存 Gemini CLI、Grok Build 供应商：关键字段存回行，其余改动作为全局
    /// 设置写进 live（三方比较）。直连模式下编辑当前供应商、或新增第一个供应商时，关键
    /// 字段在同一次写入里换进 live；代理模式下编辑路由那家，全局设置写完后按新行重写代理
    /// 契约。
    fn save_gemini_or_grok_from_editor(
        state: &AppState,
        app_type: AppType,
        provider: Provider,
        editor: EditorSave,
        kind: EditorSaveKind,
    ) -> Result<bool, AppError> {
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let mode = crate::mode::current::mode_state(&app_type);
        let existing = Self::provider_for_edit_mode(state, &app_type, &provider.id, &mode)?;
        let stored = existing.as_ref().map(|row| &row.settings_config);
        let mut provider = provider;
        enum Edits {
            Gemini(gemini_editor::GeminiEdits),
            Grok(editor_toml::TomlEdits),
        }
        let edits = if matches!(app_type, AppType::Gemini) {
            let plan = gemini_editor::plan_save(
                stored,
                &provider.settings_config,
                &editor.base,
                editor.on_conflict,
            )?;
            provider.settings_config = plan.row_settings;
            Edits::Gemini(plan.edits)
        } else {
            let plan = grok_editor::plan_save(
                stored,
                &provider.settings_config,
                &editor.base,
                grok_direct::is_official(&provider),
                editor.on_conflict,
            )?;
            provider.settings_config = plan.row_settings;
            Edits::Grok(plan.edits)
        };
        Self::validate_provider_settings(&app_type, &provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        if kind == EditorSaveKind::Update && mode.is_proxy() {
            let previous = Self::save_cpa_route_binding(state, &app_type, &provider)?;
            let written = match &edits {
                Edits::Gemini(edits) => {
                    gemini_editor::write_live(state.db.as_ref(), edits, None, false)
                }
                Edits::Grok(edits) => {
                    grok_editor::write_live(state.db.as_ref(), edits, None, false)
                }
            }
            .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider));
            return Self::keep_cpa_route_binding_if_written(
                state,
                &app_type,
                &provider.id,
                previous,
                written,
            );
        }
        let key_fields = kind.writes_key_fields(state, &app_type, &mode, &provider.id)?;
        let set_pointer = kind == EditorSaveKind::Add;

        state.db.save_provider(&app_type, &provider)?;
        let written = match &edits {
            Edits::Gemini(edits) => gemini_editor::write_live(
                state.db.as_ref(),
                edits,
                key_fields.then_some(&provider),
                set_pointer,
            ),
            Edits::Grok(edits) => grok_editor::write_live(
                state.db.as_ref(),
                edits,
                key_fields.then_some((existing.as_ref(), &provider)),
                set_pointer,
            ),
        }
        .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider));
        Self::keep_row_if_written(state, &app_type, &provider.id, existing.as_ref(), written)
    }

    /// 编辑器保存先存行、再写 live（`written`）。写 live 失败时：文件已经发布、只是落定
    /// 状态失败的，pending 会在下次操作或启动时补完，行要留着；还没发布就失败（没有
    /// pending），撤回刚存的行。
    pub(super) fn keep_row_if_written(
        state: &AppState,
        app_type: &AppType,
        provider_id: &str,
        existing: Option<&Provider>,
        written: Result<(), AppError>,
    ) -> Result<bool, AppError> {
        let Err(error) = written else {
            return Ok(true);
        };
        if crate::mode::operation::has_pending(app_type.as_str()) {
            return Err(error);
        }
        let rollback = match existing {
            Some(existing) => state.db.save_provider(app_type, existing),
            None => state.db.delete_provider(app_type, provider_id),
        };
        if let Err(rollback) = rollback {
            log::warn!(
                "恢复 {} 供应商 '{provider_id}' 失败: {rollback}",
                app_type.as_str()
            );
        }
        Err(error)
    }

    pub(super) fn keep_cpa_route_binding_if_written(
        state: &AppState,
        app_type: &AppType,
        provider_id: &str,
        previous: Option<crate::provider::ProviderAppBinding>,
        written: Result<(), AppError>,
    ) -> Result<bool, AppError> {
        let Err(error) = written else {
            return Ok(true);
        };
        if crate::mode::operation::has_pending(app_type.as_str()) {
            return Err(error);
        }
        if let Err(rollback) =
            Self::restore_cpa_route_binding(state, app_type, provider_id, previous)
        {
            return Err(AppError::Message(format!(
                "保存 CPA 路由实例失败: {error}; 恢复 Agent 绑定也失败: {rollback}"
            )));
        }
        Err(error)
    }

    /// 代理模式下存好了这一行：它是代理路由或在 Stack 名单里时按新行重写代理契约，契约没变
    /// 就不碰客户端文件（见 [`crate::mode::controller::resync_saved_row_locked`]）。调用方
    /// 持有这个应用的切换锁。
    pub(super) fn resync_proxy_for_saved_row(
        state: &AppState,
        app_type: &AppType,
        provider: &Provider,
    ) -> Result<(), AppError> {
        futures::executor::block_on(crate::mode::controller::resync_saved_row_locked(
            state, app_type, provider,
        ))
        .map_err(AppError::Message)
    }

    fn add_claude_from_editor(
        state: &AppState,
        provider: Provider,
        editor: EditorSave,
    ) -> Result<bool, AppError> {
        let app_type = AppType::Claude;
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let mut provider = provider;
        Self::normalize_provider_if_claude(&app_type, &mut provider);
        let plan = claude_editor::plan_save(None, &provider.settings_config, &editor.base)?;
        provider.settings_config = plan.row_settings.clone();
        Self::validate_provider_settings(&app_type, &provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        let existing = state.db.get_provider_by_id(&provider.id, &app_type)?;
        let first = crate::mode::current::provider_for(
            &state.db,
            &app_type,
            crate::mode::current::Purpose::Direct,
        )?
        .is_none();
        state.db.save_provider(&app_type, &provider)?;

        let key_fields = first.then_some(claude_editor::KeyFieldWrite {
            prev: None,
            target: &provider,
            set_pointer: true,
        });
        let written =
            claude_editor::write_live(state.db.as_ref(), &plan, editor.on_conflict, key_fields);
        Self::keep_row_if_written(state, &app_type, &provider.id, existing.as_ref(), written)
    }

    /// 和其他编辑器一样先存行、再写 live：写 live 失败且没有 pending 时撤回行；已经发布的
    /// 由 pending 补完，行和 live 不会对不上。
    fn update_claude_from_editor(
        state: &AppState,
        provider: Provider,
        editor: EditorSave,
    ) -> Result<bool, AppError> {
        let app_type = AppType::Claude;
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let mode = crate::mode::current::mode_state(&app_type);
        let existing = Self::provider_for_edit_mode(state, &app_type, &provider.id, &mode)?;
        let mut provider = provider;
        Self::normalize_provider_if_claude(&app_type, &mut provider);
        let plan = claude_editor::plan_save(
            existing.as_ref().map(|row| &row.settings_config),
            &provider.settings_config,
            &editor.base,
        )?;
        provider.settings_config = plan.row_settings.clone();
        Self::validate_provider_settings(&app_type, &provider)?;
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        if mode.is_proxy() {
            let previous = Self::save_cpa_route_binding(state, &app_type, &provider)?;
            let written =
                claude_editor::write_live(state.db.as_ref(), &plan, editor.on_conflict, None)
                    .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider));
            return Self::keep_cpa_route_binding_if_written(
                state,
                &app_type,
                &provider.id,
                previous,
                written,
            );
        }
        // 代理模式下 live 的关键字段是代理契约，这里只写全局改动；编辑的是代理路由那家
        // 或 Stack 名单里的一家时，写完按新行重写契约（契约没变就不动）。直连指针那家在
        // 退出代理时写回。
        let key_fields = EditorSaveKind::Update
            .writes_key_fields(state, &app_type, &mode, &provider.id)?
            .then_some(claude_editor::KeyFieldWrite {
                prev: existing.as_ref(),
                target: &provider,
                set_pointer: false,
            });

        state.db.save_provider(&app_type, &provider)?;
        let written =
            claude_editor::write_live(state.db.as_ref(), &plan, editor.on_conflict, key_fields)
                .and_then(|()| Self::resync_proxy_for_saved_row(state, &app_type, &provider));
        Self::keep_row_if_written(state, &app_type, &provider.id, existing.as_ref(), written)
    }
}
