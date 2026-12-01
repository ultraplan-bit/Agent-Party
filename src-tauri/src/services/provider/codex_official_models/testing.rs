use super::*;

/// 调用记录：拉取时用的身份、版本、带的 etag。
pub(crate) type Calls = Arc<Mutex<Vec<(String, String, Option<String>)>>>;

pub(crate) struct Fake {
    pub version: Option<String>,
    pub responses: Arc<Mutex<Vec<Fetch>>>,
    pub bundled: Option<Vec<Value>>,
    /// 钥匙串里的登录（测试可以中途换掉）。
    pub keychain: Arc<Mutex<CodexKeychainLogin>>,
    /// 读了几次钥匙串。
    pub keychain_reads: Arc<std::sync::atomic::AtomicUsize>,
    pub now: Arc<Mutex<u64>>,
    pub calls: Calls,
    /// 拉取时顺带做的事（模拟拿锁前后之间登录变了、通知测试拉取发生了）。
    pub on_fetch: Option<Box<dyn Fn() + Send + Sync>>,
}

impl Fake {
    pub fn install(self) {
        let Fake {
            version,
            responses,
            bundled,
            keychain,
            keychain_reads,
            now,
            calls,
            on_fetch,
        } = self;
        set_test_env(Env {
            codex_version: Box::new(move || version.clone()),
            fetch: Box::new(move |login, version, etag| {
                calls.lock().unwrap().push((
                    login.identity.clone(),
                    version.to_string(),
                    etag.map(str::to_string),
                ));
                let response = {
                    let mut responses = responses.lock().unwrap();
                    if responses.is_empty() {
                        Fetch::Failed("no scripted response".to_string())
                    } else {
                        responses.remove(0)
                    }
                };
                if let Some(on_fetch) = &on_fetch {
                    on_fetch();
                }
                response
            }),
            bundled: Box::new(move || bundled.clone().ok_or(BundledSkip::NoCli)),
            keychain: Box::new(move || {
                keychain_reads.fetch_add(1, Ordering::SeqCst);
                keychain.lock().unwrap().clone()
            }),
            now: Box::new(move || *now.lock().unwrap()),
        });
    }
}

/// 一份新近刷新过的 ChatGPT 登录。
pub(crate) fn login(account: &str, sub: &str) -> Value {
    serde_json::json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": crate::codex_config::test_codex_id_token(sub),
            "access_token": format!("access-{sub}"),
            "refresh_token": format!("refresh-{sub}"),
            "account_id": account,
        },
        "last_refresh": chrono::Utc::now().to_rfc3339(),
    })
}

/// 合格的官方行（只有新的指令字段，和 0.158 的缓存一样）。
pub(crate) fn native_models(slugs: &[(&str, i64)]) -> Vec<Value> {
    slugs
        .iter()
        .map(|(slug, priority)| {
            serde_json::json!({
                "slug": slug,
                "priority": priority,
                "visibility": "list",
                "comp_hash": "3000",
                "model_messages": { "instructions_template": "T" },
                "supports_reasoning_summaries": true,
                "supports_parallel_tool_calls": true,
            })
        })
        .collect()
}

pub(crate) fn cache_fetched_at(identity: &str) -> Option<u64> {
    read_cache().get(identity).map(|entry| entry.fetched_at)
}

pub(crate) fn seed_cache(identity: &str, fetched_at: u64, version: &str, models: Vec<Value>) {
    store_entry(
        identity,
        Entry {
            fetched_at,
            etag: Some("\"etag-1\"".to_string()),
            client_version: version.to_string(),
            models,
        },
    );
}
