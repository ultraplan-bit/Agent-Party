//! 供应商连通性检查命令
//!
//! 注意：本检查只探测 base_url 是否可达，不发真实大模型请求，也不触碰故障转移
//! 熔断器（熔断器由真实转发流量驱动）。详见 `services::stream_check`。

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::model_connectivity::{
    ModelConnectivityService, ModelConnectivityTestRequest, ModelConnectivityTestResult,
};
use crate::services::stream_check::{StreamCheckConfig, StreamCheckResult, StreamCheckService};
use crate::store::AppState;
use tauri::State;

/// 连通性检查（单个供应商）
#[tauri::command]
pub async fn stream_check_provider(
    state: State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<StreamCheckResult, AppError> {
    let app_type: AppType = app_type.parse()?;
    let providers = state.db.get_provider_rows(&app_type)?;
    let provider = providers
        .get(&provider_id)?
        .ok_or_else(|| AppError::Message(format!("供应商 {provider_id} 不存在")))?;

    StreamCheckService::check_with_retry(&app_type, provider, &StreamCheckConfig::default(), None)
        .await
}

/// 真实模型连通性测试（直接使用请求参数，适用于未保存的编辑草稿或自定义测试）
#[tauri::command]
pub async fn test_model_connectivity(
    request: ModelConnectivityTestRequest,
) -> Result<ModelConnectivityTestResult, AppError> {
    ModelConnectivityService::run_test(request).await
}

/// 真实模型连通性测试（针对已保存的供应商，允许覆盖测试模型、请求预设与测试内容）
#[tauri::command]
pub async fn test_provider_model_connectivity(
    state: State<'_, AppState>,
    app_type: String,
    provider_id: String,
    model: Option<String>,
    preset: Option<String>,
    prompt: Option<String>,
) -> Result<ModelConnectivityTestResult, AppError> {
    let app_type: AppType = app_type.parse()?;
    let providers = state.db.get_provider_rows(&app_type)?;
    let provider = providers
        .get(&provider_id)?
        .ok_or_else(|| AppError::Message(format!("供应商 {provider_id} 不存在")))?;

    let req = ModelConnectivityService::resolve_provider_request(
        &app_type,
        provider,
        model,
        preset,
        prompt,
    )?;
    ModelConnectivityService::run_test(req).await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use crate::app_config::AppType;
    use crate::database::Database;
    use crate::provider::Provider;
    use crate::store::AppState;

    /// The frontend reaches this command over IPC with `appType`, so it must
    /// accept the same app ids (aliases, any case) as the other commands.
    #[test]
    fn app_type_arg_accepts_the_same_ids_as_other_commands() {
        let db = Arc::new(Database::memory().unwrap());
        // Official providers fail before any network probe, which shows the
        // lookup found the provider under the right app.
        for app in [
            AppType::Claude,
            AppType::Kimi,
            AppType::Omp,
            AppType::Copilot,
            AppType::WorkBuddy,
            AppType::CodeBuddy,
        ] {
            let mut provider = Provider::with_id(
                format!("official-{app}"),
                "Official".into(),
                json!({}),
                None,
            );
            provider.category = Some("official".into());
            db.save_provider(&app, &provider).unwrap();
        }
        let app = tauri::test::mock_builder()
            .manage(AppState::new(db))
            .invoke_handler(tauri::generate_handler![super::stream_check_provider])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .unwrap();
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let check = |app_type: &str, provider_id: &str| {
            tauri::test::get_ipc_response(
                &webview,
                tauri::webview::InvokeRequest {
                    cmd: "stream_check_provider".into(),
                    callback: tauri::ipc::CallbackFn(0),
                    error: tauri::ipc::CallbackFn(1),
                    url: "http://tauri.localhost".parse().unwrap(),
                    body: tauri::ipc::InvokeBody::Json(
                        json!({"appType": app_type, "providerId": provider_id}),
                    ),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.to_string(),
                },
            )
            .unwrap_err()
        };

        let official = json!("Official providers do not expose a reachability-check target");
        for (app_type, provider_id) in [
            ("claude", "official-claude"),
            ("Claude", "official-claude"),
            (" CLAUDE ", "official-claude"),
            ("kimi-code", "official-kimi"),
            ("oh-my-pi", "official-omp"),
            ("github-copilot", "official-copilot"),
            ("work_buddy", "official-workbuddy"),
        ] {
            assert_eq!(check(app_type, provider_id), official, "{app_type}");
        }

        let missing_codebuddy = check("codebuddy", "missing-codebuddy");
        assert_ne!(missing_codebuddy, json!("Unsupported app id: 'codebuddy'"));

        let unknown = check("open-code", "official-claude");
        let unknown = unknown.as_str().unwrap();
        assert!(
            unknown.contains("Unsupported app id: 'open-code'"),
            "{unknown}"
        );
    }
}
