//! 官方供应商预设及其首次初始化和手动添加操作。
//!
//! 字段与前端预设保持一致，参见：
//! - `src/config/claudeProviderPresets.ts`（"Claude Official"）
//! - `src/config/codexProviderPresets.ts`（"OpenAI Official"）
//! - `src/config/geminiProviderPresets.ts`（"Google Official"）
//! - `src/components/providers/forms/GrokBuildProviderForm.tsx`（"Grok Official"）

use crate::app_config::AppType;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, Connection, OptionalExtension};

pub const CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID: &str = "claude-desktop-official";
pub const CODEX_OFFICIAL_PROVIDER_ID: &str = "codex-official";
pub const GROKBUILD_OFFICIAL_PROVIDER_ID: &str = "grokbuild-official";

/// 单条官方供应商种子定义。
pub(crate) struct OfficialProviderSeed {
    pub id: &'static str,
    pub app_type: AppType,
    pub name: &'static str,
    pub website_url: &'static str,
    pub icon: &'static str,
    pub icon_color: &'static str,
    /// settings_config 的 JSON 字符串，每个 app 结构不同。
    pub settings_config_json: &'static str,
}

/// 首次初始化和手动添加共用的官方预设。
///
/// id 固定，便于幂等检查；name 直接用英文原名（与前端预设一致），不做 i18n。
pub(crate) const OFFICIAL_SEEDS: &[OfficialProviderSeed] = &[
    OfficialProviderSeed {
        id: "claude-official",
        app_type: AppType::Claude,
        name: "Claude Official",
        website_url: "https://www.anthropic.com/claude-code",
        icon: "anthropic",
        icon_color: "#D4915D",
        // 空 env 让用户走 Claude CLI 默认认证流程
        settings_config_json: r#"{"env":{}}"#,
    },
    OfficialProviderSeed {
        id: CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID,
        app_type: AppType::ClaudeDesktop,
        name: "Claude Desktop Official",
        website_url: "https://claude.com/download",
        icon: "anthropic",
        icon_color: "#D4915D",
        // 空 env 只是占位；切换该 provider 时会恢复 Claude Desktop 1P 模式
        settings_config_json: r#"{"env":{}}"#,
    },
    OfficialProviderSeed {
        id: CODEX_OFFICIAL_PROVIDER_ID,
        app_type: AppType::Codex,
        name: "OpenAI Official",
        website_url: "https://chatgpt.com/codex",
        icon: "openai",
        icon_color: "#00A67E",
        // 空 auth + 空 config 让用户走 ChatGPT Plus/Pro OAuth
        settings_config_json: r#"{"auth":{},"config":""}"#,
    },
    OfficialProviderSeed {
        id: "gemini-official",
        app_type: AppType::Gemini,
        name: "Google Official",
        website_url: "https://ai.google.dev/",
        icon: "gemini",
        icon_color: "#4285F4",
        // 空 env + 空 config 让用户走 Google OAuth
        settings_config_json: r#"{"env":{},"config":{}}"#,
    },
    OfficialProviderSeed {
        id: GROKBUILD_OFFICIAL_PROVIDER_ID,
        app_type: AppType::GrokBuild,
        name: "Grok Official",
        website_url: "https://x.ai/grok",
        icon: "grok",
        icon_color: "currentColor",
        // 空 config = 不写自定义模型表，Grok CLI 回落到自带的 xAI OAuth 登录
        settings_config_json: r#"{"config":""}"#,
    },
];

/// 判断给定的 provider id 是否属于内置官方种子。
///
/// 单一事实源：直接扫描 `OFFICIAL_SEEDS`，避免在多处重复维护 id 列表。
pub(crate) fn is_official_seed_id(id: &str) -> bool {
    OFFICIAL_SEEDS.iter().any(|seed| seed.id == id)
}

impl Database {
    /// 判断指定 app 下是否存在非官方种子的供应商。
    ///
    /// 比 `get_all_providers` 轻量得多：只读 id 列、无 endpoint 子查询、首条命中即返回。
    /// 用于 `import_default_config` 决定是否跳过 live 导入。
    pub fn has_non_official_seed_provider(&self, app_type: &AppType) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare("SELECT provider_id FROM provider_app_bindings WHERE app_type = ?1")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let mut rows = stmt
            .query(params![app_type])
            .map_err(|e| AppError::Database(e.to_string()))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let id: String = row.get(0).map_err(|e| AppError::Database(e.to_string()))?;
            if id == crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID {
                continue;
            }
            if !is_official_seed_id(&id) {
                return Ok(true);
            }
        }
        if super::providers::managed_cpa_gateway_provider_exists(&conn, app_type)? {
            return Ok(true);
        }
        Ok(false)
    }

    /// 在新库首次导入原生配置后追加官方预设，保留已有卡片及其顺序。
    pub fn init_default_official_providers(&self) -> Result<usize, AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn.transaction()?;
        let seeded: Option<String> = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'official_providers_seeded'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match seeded.as_deref() {
            None | Some("true") => return Ok(0),
            Some("false") => {}
            Some(_) => {
                return Err(AppError::Database(
                    "Invalid official_providers_seeded value".into(),
                ))
            }
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut inserted = 0;
        for seed in OFFICIAL_SEEDS {
            inserted += insert_official_seed(&tx, seed, now_ms)?;
        }
        tx.execute(
            "UPDATE settings SET value = 'true' WHERE key = 'official_providers_seeded'",
            [],
        )?;
        tx.commit()?;
        Ok(inserted)
    }

    /// 用户主动添加官方预设，或手动导入有效的 Grok 官方配置。
    /// 已有同一预设时保留用户的设置并返回 false。
    pub fn ensure_official_seed_by_id(
        &self,
        seed_id: &str,
        app_type: AppType,
    ) -> Result<bool, AppError> {
        let seed = OFFICIAL_SEEDS
            .iter()
            .find(|s| s.id == seed_id && s.app_type == app_type)
            .ok_or_else(|| {
                AppError::Database(format!(
                    "unknown official seed: id={seed_id}, app_type={app_type}"
                ))
            })?;
        let conn = lock_conn!(self.conn);
        Ok(insert_official_seed(&conn, seed, chrono::Utc::now().timestamp_millis())? > 0)
    }
}

fn insert_official_seed(
    conn: &Connection,
    seed: &OfficialProviderSeed,
    now_ms: i64,
) -> Result<usize, AppError> {
    let settings: serde_json::Value = serde_json::from_str(seed.settings_config_json)
        .map_err(|e| AppError::Database(format!("Seed JSON parse failed for {}: {e}", seed.id)))?;
    let connection = crate::provider::UnifiedConnection {
        auth: crate::provider::ProviderAuth::NativeLogin,
        official_app: Some(seed.app_type.as_str().to_string()),
        ..Default::default()
    };
    let conn_json = serde_json::to_string(&connection)
        .map_err(|e| AppError::Database(format!("Seed connection JSON failed: {e}")))?;
    let inserted = conn.execute(
        "INSERT INTO providers (
            id, name, protocol, category, connection_config, website_url,
            created_at, sort_index, icon, icon_color, updated_at
         )
         VALUES (?1, ?2, 'official', 'official', ?3, ?4, ?5,
                 (SELECT COALESCE(MAX(sort_index) + 1, 0) FROM providers), ?6, ?7, ?5)
         ON CONFLICT (id) DO NOTHING",
        params![
            seed.id,
            seed.name,
            conn_json,
            seed.website_url,
            now_ms,
            seed.icon,
            seed.icon_color
        ],
    )?;
    conn.execute(
        "INSERT INTO provider_app_bindings (
            provider_id, app_type, sort_index, app_config, app_meta
         )
         VALUES (?1, ?2,
                 (SELECT COALESCE(MAX(sort_index) + 1, 0) FROM provider_app_bindings WHERE app_type = ?2),
                 ?3, '{}')
         ON CONFLICT (provider_id, app_type) DO NOTHING",
        params![seed.id, seed.app_type, settings.to_string()],
    )?;
    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_only_seeds_an_explicitly_pending_database() -> Result<(), AppError> {
        let db = Database::memory()?;
        assert_eq!(db.init_default_official_providers()?, OFFICIAL_SEEDS.len());
        db.delete_provider(&AppType::Codex, CODEX_OFFICIAL_PROVIDER_ID)?;
        assert_eq!(db.init_default_official_providers()?, 0);
        assert!(!db.provider_exists(CODEX_OFFICIAL_PROVIDER_ID, &AppType::Codex)?);

        lock_conn!(db.conn).execute(
            "DELETE FROM settings WHERE key = 'official_providers_seeded'",
            [],
        )?;
        db.create_tables()?;
        assert_eq!(db.init_default_official_providers()?, 0);
        assert!(!db.provider_exists(CODEX_OFFICIAL_PROVIDER_ID, &AppType::Codex)?);
        assert_eq!(db.get_setting("official_providers_seeded")?, None);

        db.set_setting("official_providers_seeded", "invalid")?;
        assert!(db.init_default_official_providers().is_err());
        assert!(!db.provider_exists(CODEX_OFFICIAL_PROVIDER_ID, &AppType::Codex)?);
        Ok(())
    }

    #[test]
    fn failed_first_seed_rolls_back_and_can_retry() -> Result<(), AppError> {
        let db = Database::memory()?;
        lock_conn!(db.conn).execute_batch(
            "CREATE TRIGGER fail_seed BEFORE INSERT ON providers WHEN NEW.id = 'codex-official'
             BEGIN SELECT RAISE(ABORT, 'seed write failed'); END;",
        )?;
        assert!(db.init_default_official_providers().is_err());
        assert!(db.is_providers_empty()?);
        assert_eq!(
            db.get_setting("official_providers_seeded")?.as_deref(),
            Some("false")
        );
        lock_conn!(db.conn).execute_batch("DROP TRIGGER fail_seed")?;
        assert_eq!(db.init_default_official_providers()?, OFFICIAL_SEEDS.len());
        Ok(())
    }

    #[test]
    fn official_seeds_include_claude_desktop() {
        let seed = OFFICIAL_SEEDS
            .iter()
            .find(|seed| seed.id == CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID)
            .expect("claude desktop official seed");

        assert_eq!(seed.app_type, AppType::ClaudeDesktop);
        assert!(is_official_seed_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID));
    }

    #[test]
    fn official_seeds_include_grokbuild() {
        let seed = OFFICIAL_SEEDS
            .iter()
            .find(|seed| seed.id == GROKBUILD_OFFICIAL_PROVIDER_ID)
            .expect("grok build official seed");

        assert_eq!(seed.app_type, AppType::GrokBuild);
        assert!(is_official_seed_id(GROKBUILD_OFFICIAL_PROVIDER_ID));
        // 空 config = 官方登录态：切换时不注入自定义模型表
        assert_eq!(seed.settings_config_json, r#"{"config":""}"#);
    }
}

#[cfg(test)]
mod ensure_official_seed_tests {
    use crate::app_config::AppType;
    use crate::database::{
        Database, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID,
        GROKBUILD_OFFICIAL_PROVIDER_ID,
    };

    #[test]
    fn ensure_inserts_when_missing() {
        let db = Database::memory().expect("memory db");
        let inserted = db
            .ensure_official_seed_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, AppType::ClaudeDesktop)
            .expect("ensure ok");
        assert!(inserted, "should insert when missing");

        let provider = db
            .get_provider_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, &AppType::ClaudeDesktop)
            .expect("query ok")
            .expect("provider exists after ensure");

        assert_eq!(provider.id, CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID);
        assert_eq!(provider.name, "Claude Desktop Official");
        assert_eq!(provider.category.as_deref(), Some("official"));
        assert_eq!(provider.icon.as_deref(), Some("anthropic"));
        assert_eq!(provider.icon_color.as_deref(), Some("#D4915D"));
    }

    #[test]
    fn ensure_skips_when_present_and_preserves_customization() {
        let db = Database::memory().expect("memory db");
        db.init_default_official_providers().expect("seed");

        let mut renamed = db
            .get_provider_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, &AppType::ClaudeDesktop)
            .expect("query ok")
            .expect("seed present");
        renamed.name = "My Custom Backup".to_string();
        db.save_provider(&AppType::ClaudeDesktop, &renamed)
            .expect("save customization");

        let inserted = db
            .ensure_official_seed_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, AppType::ClaudeDesktop)
            .expect("ensure ok");
        assert!(!inserted, "should skip when present");

        let after = db
            .get_provider_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, &AppType::ClaudeDesktop)
            .expect("query ok")
            .expect("still present");
        assert_eq!(
            after.name, "My Custom Backup",
            "customization must not be overwritten"
        );
    }

    #[test]
    fn ensure_recreates_codex_official_seed_after_deletion() {
        let db = Database::memory().expect("memory db");
        db.init_default_official_providers().expect("seed");
        db.delete_provider(&AppType::Codex, CODEX_OFFICIAL_PROVIDER_ID)
            .expect("delete Codex official");

        let inserted = db
            .ensure_official_seed_by_id(CODEX_OFFICIAL_PROVIDER_ID, AppType::Codex)
            .expect("ensure Codex official");
        assert!(inserted);
        let provider = db
            .get_provider_by_id(CODEX_OFFICIAL_PROVIDER_ID, &AppType::Codex)
            .expect("query")
            .expect("Codex official restored");
        assert_eq!(provider.category.as_deref(), Some("official"));
        assert_eq!(provider.settings_config["auth"], serde_json::json!({}));
    }

    #[test]
    fn ensure_recreates_grokbuild_official_seed_after_deletion() {
        let db = Database::memory().expect("memory db");
        db.init_default_official_providers().expect("seed");
        db.delete_provider(&AppType::GrokBuild, GROKBUILD_OFFICIAL_PROVIDER_ID)
            .expect("delete Grok Build official");

        let inserted = db
            .ensure_official_seed_by_id(GROKBUILD_OFFICIAL_PROVIDER_ID, AppType::GrokBuild)
            .expect("ensure Grok Build official");
        assert!(inserted);
        let provider = db
            .get_provider_by_id(GROKBUILD_OFFICIAL_PROVIDER_ID, &AppType::GrokBuild)
            .expect("query")
            .expect("Grok Build official restored");
        assert_eq!(provider.category.as_deref(), Some("official"));
        // 空 config：切换时不注入自定义模型表，Grok CLI 回落到自带 OAuth 登录
        assert_eq!(provider.settings_config["config"], serde_json::json!(""));
    }

    #[test]
    fn ensure_rejects_unknown_seed() {
        let db = Database::memory().expect("memory db");
        let result = db.ensure_official_seed_by_id("nonexistent-id", AppType::ClaudeDesktop);
        assert!(result.is_err(), "unknown seed id should be Err");
    }

    #[test]
    fn ensure_rejects_seed_app_type_mismatch() {
        let db = Database::memory().expect("memory db");
        let result =
            db.ensure_official_seed_by_id(CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, AppType::Claude);
        assert!(result.is_err(), "(id, app_type) mismatch should be Err");
    }
}
