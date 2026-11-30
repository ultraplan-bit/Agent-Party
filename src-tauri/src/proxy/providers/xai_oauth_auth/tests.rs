use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

mod accounts;
mod protocol;
mod refresh;
mod storage;

fn unsigned_jwt(payload: &serde_json::Value) -> String {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#);
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(payload).unwrap());
    format!("{header}.{payload}.")
}

fn test_account(
    id: &str,
    login: &str,
    authenticated_at: i64,
    requires_reauth: bool,
) -> XaiAccountData {
    XaiAccountData {
        account_id: id.to_string(),
        login: Some(login.to_string()),
        refresh_token: format!("refresh-{id}"),
        authenticated_at,
        requires_reauth,
    }
}
