//! 官方与自带模型卡片的终端启动参数。

use super::card_validation::invalid;
use super::settings::reasoning_effort_of;
use super::{
    is_byok_settings, validate_provider, CopilotLaunch, CopilotProjection, BYOK_ENV_KEYS, MODEL_ENV,
};
use crate::error::AppError;
use serde_json::Value;

/// 准备在终端里启动某张卡（自带模型卡要先确认已经添加进 `providers.json`，见
/// `copilot_direct::terminal_launch`）。两种卡都清掉所有 `COPILOT_PROVIDER_*`：rc 里 export
/// 的 BYOK 变量会让官方卡悄悄变成自带模型，也会让 Copilot 完全忽略 `providers.json`。
pub(crate) fn prepare_launch(id: &str, settings: &Value) -> Result<CopilotLaunch, AppError> {
    validate_provider(id, settings)?;
    let mut env: Vec<(&'static str, Option<String>)> =
        BYOK_ENV_KEYS.iter().map(|key| (*key, None)).collect();
    if !is_byok_settings(settings) {
        let projection = CopilotProjection::of(settings);
        return Ok(CopilotLaunch {
            model: projection.model,
            env,
            byok: false,
            reasoning_effort: projection.reasoning_effort,
        });
    }
    let model = settings
        .pointer("/models/0/id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            invalid(
                "copilot.validation.missing_model",
                "自带模型至少要有一个模型",
                "Bring-your-own-model providers need at least one model",
            )
        })?;
    env.push((MODEL_ENV, None));
    Ok(CopilotLaunch {
        model: Some(format!("{id}/{model}")),
        env,
        byok: true,
        reasoning_effort: reasoning_effort_of(settings),
    })
}
