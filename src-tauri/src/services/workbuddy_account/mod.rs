//! WorkBuddy 桌面端的官方账号：在 Agent Party 里收录、切换。
//!
//! WorkBuddy（Electron）由桌面端自己完成登录（微信 / 企业微信 / 腾讯云账号，私有接口），
//! Agent Party 发起不了登录，只能把桌面端已经登好的那份凭据「拍快照」，以后再还原回去。
//!
//! 凭据是一组文件，必须一起存、一起还原：
//! - `<auth 目录>/workbuddy-desktop.info`：登录会话（`account` / `auth` / `accounts` …）。
//!   敏感字段是 WorkBuddy 的字段级加密信封 `{"$wbEncrypted":1,"envelope":"…"}`，Agent Party
//!   不解密，只读明文字段做展示（uid、类型、到期时间）；整份按字节原样保存。
//! - `<auth 目录>/workbuddy-desktop.info.<hash>.observation.json`：WorkBuddy 的登录观测记录。
//! - `~/.workbuddy/keyblob`：解密上面那些信封用的密钥包，可能会轮换，所以跟 `.info` 绑在一起。
//!
//! 登出标记是 `workbuddy-desktop.info.logged-out`（WorkBuddy `main/file-authentication-storage.js`
//! 的 `hasLogoutMarker` → `dev-env-override.js` 的 `getLogoutMarkerPath`：`${path}.logged-out`）。
//! 标记在时 WorkBuddy 无视 `.info`、当作没登录；还原账号时要删掉它。
//!
//! 几条规矩：
//! - 快照只在本机有效：加密信封依赖 keyblob 和系统级保护，换台电脑大概率解不开。
//!   账号表存在 Agent Party 配置目录（`workbuddy_accounts.json`，0600），不参与云同步。
//! - 切换前 WorkBuddy 必须已退出：运行中的 WorkBuddy 会 fs.watch 这些文件并回写覆盖。
//! - 切换前先把当前那组文件收回到当前账号的副本（WorkBuddy 可能已经刷新过 token）。
//!   认不出账号的整组原样暂存到 `workbuddy-login-stash.json`，切走也不会丢。
//! - 从 Agent Party 删账号只删自己的副本，不替 WorkBuddy 登出。
//! - 只管 `workbuddy-desktop`：不要和 WorkBuddy AI（`workbuddy-desktop-ai.info`、
//!   `~/.workbuddy-ai`）或 CodeBuddy（`Tencent-Cloud.coding-copilot.info`）混淆。
//! - 额度只能经运行中的 WorkBuddy 的本地 IPC 只读查当前登着的号，结果缓存进账号表（见 [`quota`]）。

mod live;
mod quota;
mod reauth;

use live::{live_account, plain};
pub use live::{user_data_dir, workbuddy_running, WorkBuddyPaths};
use reauth::PendingReauth;

use crate::sync_utils::MutexExt;
pub use quota::{account_quota, WorkBuddyQuota, WorkBuddyQuotaSnapshot};

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::AppError;

const STORE_FILENAME: &str = "workbuddy_accounts.json";
const STASH_FILENAME: &str = "workbuddy-login-stash.json";
/// 「重新登录」的结果留这么久给界面读（界面按 `id` 只提示一次）。
const REAUTH_NOTICE: Duration = Duration::from_secs(10 * 60);

/// 一组凭据文件的原样字节（base64 存在账号表里）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Bundle {
    info: String,
    /// 文件名 → 内容
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    observations: BTreeMap<String, String>,
    /// 收录时 keyblob 不存在就是 `None`，还原时不动 keyblob
    #[serde(default, skip_serializing_if = "Option::is_none")]
    keyblob: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountData {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nickname: Option<String>,
    /// 版型 / 套餐（来自 WorkBuddy 明文画像的 `editionType`，如 free / pro）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    /// 会话到期（秒）；明文才有
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    /// 刷新凭据到期（秒）；过了就切不过去了
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_expires_at: Option<i64>,
    bundle: Bundle,
    /// 第一次收录的时间（秒）
    added_at: i64,
    /// 最近一次收回副本的时间（秒）
    captured_at: i64,
    /// 最近一次经 WorkBuddy 查到的套餐与积分（不敏感）；WorkBuddy 没运行时照样显示它
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quota: Option<WorkBuddyQuotaSnapshot>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoreFile {
    #[serde(skip)]
    load_error: Option<String>,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    accounts: BTreeMap<String, AccountData>,
    /// 用户手动删掉的账号 id：别再被自动收录悄悄加回来（切换时例外，见 `absorb_known`）。
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    dismissed: BTreeSet<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkBuddyAccount {
    pub id: String,
    pub kind: Option<String>,
    pub nickname: Option<String>,
    /// 版型 / 套餐（WorkBuddy 明文画像里的 `editionType`，如 free / pro）
    pub plan: Option<String>,
    pub expires_at: Option<i64>,
    pub refresh_expires_at: Option<i64>,
    pub added_at: i64,
    pub captured_at: i64,
    /// 明文的刷新到期时间已经过了：还原回去 WorkBuddy 也得重新登录
    pub expired: bool,
}

impl WorkBuddyAccount {
    /// 界面上显示的名字：明文昵称 > uid。
    pub fn label(&self) -> String {
        self.nickname.clone().unwrap_or_else(|| self.id.clone())
    }
}

impl From<&AccountData> for WorkBuddyAccount {
    fn from(data: &AccountData) -> Self {
        Self {
            id: data.id.clone(),
            kind: data.kind.clone(),
            nickname: data.nickname.clone(),
            plan: data.plan.clone(),
            expires_at: data.expires_at,
            refresh_expires_at: data.refresh_expires_at,
            added_at: data.added_at,
            captured_at: data.captured_at,
            expired: data
                .refresh_expires_at
                .is_some_and(|at| at <= chrono::Utc::now().timestamp()),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkBuddyAccountStatus {
    pub accounts: Vec<WorkBuddyAccount>,
    /// WorkBuddy 现在登着的、已收录的号
    pub current_account_id: Option<String>,
}

/// WorkBuddy 这边当前的登录情况（界面提示用）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBuddyLiveState {
    pub running: bool,
    /// 有 `.info` 且没有登出标记
    pub signed_in: bool,
    /// 当前登录认得出是谁（uid 是明文）
    pub recognized: bool,
    /// 当前登录已经收录过
    pub imported: bool,
    /// 最近一次「重新登录」的结果（留一会儿，界面按 `id` 只提示一次）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reauth: Option<WorkBuddyReauthOutcome>,
}

/// 「重新登录」的结果：登回了原来的号（替换了它的快照），还是登进了别的号（按普通收录处理）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkBuddyReauthOutcome {
    /// 这次结果的标识（完成时刻，毫秒）
    pub id: i64,
    /// 发起重新登录的账号
    pub target_id: String,
    pub target_login: String,
    /// 实际登进来的账号
    pub account_id: String,
    pub login: String,
    /// 登回的就是目标账号
    pub same_account: bool,
    /// 登进了别的号，而且是新收录的
    pub created: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportOutcome {
    pub account: WorkBuddyAccount,
    /// 新收录的（否则是更新了已有账号的副本）
    pub created: bool,
}

/// 从 `.info` 明文字段里认出来的身份。
#[derive(Debug, Clone, PartialEq)]
struct Identity {
    id: String,
    kind: Option<String>,
    nickname: Option<String>,
    /// 版型 / 套餐；`.info` 里没有明文，从 WorkBuddy 的明文画像补
    plan: Option<String>,
    expires_at: Option<i64>,
    refresh_expires_at: Option<i64>,
}

enum LiveLogin {
    /// 没有 `.info`，或者有登出标记
    None,
    Known {
        bundle: Bundle,
        identity: Identity,
    },
    /// 读得到但认不出账号（uid 也加密了、格式变了）
    Unrecognized(Bundle),
}

pub type RunningCheck = Arc<dyn Fn() -> bool + Send + Sync>;

pub struct WorkBuddyAccountManager {
    data_dir: PathBuf,
    paths: WorkBuddyPaths,
    running: RunningCheck,
    /// 账号表；同时充当所有改动（含写 WorkBuddy 的文件）的互斥锁
    store: Mutex<StoreFile>,
    /// 额度查询同一时间只开一条 WBIPC 会话
    quota_gate: tokio::sync::Mutex<()>,
    /// 进行中的「重新登录」（只在内存里；先拿 `store` 锁再拿它）
    reauth: Mutex<Option<PendingReauth>>,
    /// 最近一次「重新登录」的结果和完成时刻
    reauth_outcome: Mutex<Option<(Instant, WorkBuddyReauthOutcome)>>,
}

impl WorkBuddyAccountManager {
    pub fn new(data_dir: PathBuf) -> Self {
        Self::with_paths(
            data_dir,
            WorkBuddyPaths::system(),
            Arc::new(workbuddy_running),
        )
    }

    pub fn with_paths(data_dir: PathBuf, paths: WorkBuddyPaths, running: RunningCheck) -> Self {
        let path = data_dir.join(STORE_FILENAME);
        let store = crate::config::load_json_or_set_aside(&path, "WorkBuddyAccount")
            .unwrap_or_else(|error| {
                log::error!("{error}");
                StoreFile {
                    load_error: Some(error.to_string()),
                    ..StoreFile::default()
                }
            });
        Self {
            data_dir,
            paths,
            running,
            store: Mutex::new(store),
            quota_gate: tokio::sync::Mutex::new(()),
            reauth: Mutex::new(None),
            reauth_outcome: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, StoreFile> {
        self.store.lock_recover()
    }

    /// 列出账号，并把 WorkBuddy 当前登着的那个号自动收录进来（没收录过就加，已收录就把
    /// 快照更新成最新——WorkBuddy 会刷新 token）。用户删过的号不会被自动加回来。只写
    /// Agent Party 自己的账号表，绝不碰 WorkBuddy 的凭据文件。
    pub fn status(&self) -> Result<WorkBuddyAccountStatus, AppError> {
        let mut store = self.lock();
        let current = match self.read_live() {
            Ok(LiveLogin::Known { bundle, identity }) => {
                if let Some(pending) = self.take_settled_reauth(&bundle, &identity) {
                    let account = self.settle_reauth(&mut store, pending, bundle, identity);
                    self.persist(&store)?;
                    Some(account.id)
                } else {
                    let (id, changed) = absorb_known(&mut store, bundle, identity, false);
                    if changed {
                        self.persist(&store)?;
                    }
                    id
                }
            }
            Ok(_) => None,
            Err(error) => {
                log::warn!("[WorkBuddyAccount] 读取 WorkBuddy 当前登录失败: {error}");
                None
            }
        };
        Ok(WorkBuddyAccountStatus {
            accounts: sorted_accounts(&store),
            current_account_id: current,
        })
    }

    pub fn live_state(&self) -> WorkBuddyLiveState {
        let running = (self.running)();
        let mut store = self.lock();
        let (signed_in, recognized, imported) = match self.read_live() {
            Ok(LiveLogin::Known { bundle, identity }) => {
                // 等着重新登录时顺手收下新登录，好把结果告诉界面
                if let Some(pending) = self.take_settled_reauth(&bundle, &identity) {
                    self.settle_reauth(&mut store, pending, bundle, identity.clone());
                    if let Err(error) = self.persist(&store) {
                        log::warn!("[WorkBuddyAccount] 保存重新登录的账号失败: {error}");
                    }
                }
                (true, true, store.accounts.contains_key(&identity.id))
            }
            Ok(LiveLogin::Unrecognized(_)) => (true, false, false),
            Ok(LiveLogin::None) | Err(_) => (false, false, false),
        };
        let reauth = {
            let mut outcome = self.reauth_outcome.lock_recover();
            if outcome
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() > REAUTH_NOTICE)
            {
                *outcome = None;
            }
            outcome.as_ref().map(|(_, outcome)| outcome.clone())
        };
        WorkBuddyLiveState {
            running,
            signed_in,
            recognized,
            imported,
            reauth,
        }
    }

    /// 收录 WorkBuddy 当前登录的账号（已收录的就更新副本）。
    pub fn import_current(&self) -> Result<ImportOutcome, AppError> {
        let mut store = self.lock();
        match self.read_live()? {
            LiveLogin::None => Err(AppError::localized(
                "workbuddy.account.not_signed_in",
                "WorkBuddy 当前没有登录。请先在 WorkBuddy 里登录，再回来收录。",
                "WorkBuddy is not signed in. Sign in in WorkBuddy first, then add the account here.",
            )),
            LiveLogin::Unrecognized(bundle) => {
                self.stash_unrecognized(&bundle)?;
                Err(AppError::localized(
                    "workbuddy.account.unrecognized",
                    "认不出 WorkBuddy 当前登录的账号（格式可能变了），暂时无法收录；这组凭据已原样暂存。",
                    "Couldn't recognize the account WorkBuddy is signed in with (the format may have changed). It was stashed as-is but can't be added yet.",
                ))
            }
            LiveLogin::Known { bundle, identity } => {
                let created = !store.accounts.contains_key(&identity.id);
                let account = if let Some(pending) = self.take_settled_reauth(&bundle, &identity)
                {
                    self.settle_reauth(&mut store, pending, bundle, identity)
                } else {
                    // 手动收录是明确意愿，解除之前的「删除」标记
                    store.dismissed.remove(&identity.id);
                    upsert(&mut store, bundle, identity)
                };
                self.persist(&store)?;
                Ok(ImportOutcome { account, created })
            }
        }
    }

    /// 把 WorkBuddy 的登录换成这个账号：确认未运行 → 收回当前那组 → 原子还原目标组 →
    /// 清登出标记 → 读回校验。已经是它时什么都不写。
    pub fn switch_to(&self, account_id: &str) -> Result<(), AppError> {
        let mut store = self.lock();
        let target = store
            .accounts
            .get(account_id)
            .cloned()
            .ok_or_else(|| account_not_found(account_id))?;
        if WorkBuddyAccount::from(&target).expired {
            return Err(AppError::localized(
                "workbuddy.account.expired",
                "这个账号的登录已过期，请在 WorkBuddy 里重新登录后再收录。",
                "This account's sign-in has expired. Sign in again in WorkBuddy, then add it again.",
            ));
        }
        self.ensure_quiet()?;

        let live = self.read_live()?;
        let previous = match &live {
            LiveLogin::Known { bundle, .. } | LiveLogin::Unrecognized(bundle) => {
                Some(bundle.clone())
            }
            LiveLogin::None => None,
        };
        let current = match live {
            LiveLogin::Known { bundle, identity } => {
                let id = identity.id.clone();
                if let Some(pending) = self.take_settled_reauth(&bundle, &identity) {
                    // 等着的重新登录先了结，再切走
                    self.settle_reauth(&mut store, pending, bundle, identity);
                    self.persist(&store)?;
                } else {
                    // 当前登着的号即便之前被删过也要收回来，免得切走后这份登录彻底丢了
                    let was_dismissed = store.dismissed.remove(&id);
                    if was_dismissed
                        || store.accounts.get(&id).map(|data| &data.bundle) != Some(&bundle)
                    {
                        upsert(&mut store, bundle, identity);
                        self.persist(&store)?;
                    }
                }
                Some(id)
            }
            LiveLogin::Unrecognized(bundle) => {
                self.stash_unrecognized(&bundle)?;
                None
            }
            LiveLogin::None => None,
        };
        if current.as_deref() == Some(account_id) {
            return Ok(());
        }
        // 切走以后 WorkBuddy 登的换成了别的号，还没等到的「重新登录」作废
        self.clear_reauth();
        // 收回后用最新的副本（目标就是刚收回的那个时上面已经返回了）
        let target_bundle = store
            .accounts
            .get(account_id)
            .map(|data| data.bundle.clone())
            .unwrap_or(target.bundle);

        if let Err(error) = self.restore(&target_bundle) {
            // 尽量把原来那组放回去，免得 WorkBuddy 落在半新半旧的状态
            if let Some(previous) = &previous {
                if let Err(rollback) = self.restore(previous) {
                    log::error!("[WorkBuddyAccount] 切换失败后回滚也失败: {rollback}");
                }
            }
            return Err(error);
        }
        if !self.verify(&target_bundle)? {
            return Err(AppError::localized(
                "workbuddy.account.write_verify_failed",
                "写入后核对不一致，WorkBuddy 的登录可能没有切换成功。",
                "The written sign-in did not verify; WorkBuddy may not have switched accounts.",
            ));
        }
        log::info!("[WorkBuddyAccount] 已切换 WorkBuddy 登录");
        Ok(())
    }

    /// 只删 Agent Party 里的副本，不碰 WorkBuddy 的文件。记进 `dismissed`，这样即便它正是
    /// WorkBuddy 当前登着的号，也不会被自动收录马上加回来（想找回点「收录当前登录」即可）。
    pub fn remove(&self, account_id: &str) -> Result<(), AppError> {
        let mut store = self.lock();
        if store.accounts.remove(account_id).is_none() {
            return Err(account_not_found(account_id));
        }
        store.dismissed.insert(account_id.to_string());
        let mut pending = self.reauth.lock_recover();
        if pending.as_ref().is_some_and(|p| p.target == account_id) {
            *pending = None;
        }
        drop(pending);
        self.persist(&store)
    }

    // ---------- 额度 ----------

    /// 查额度前要知道的：上次缓存、它是不是 WorkBuddy 当前登着的号、WorkBuddy 在不在运行。
    /// 顺手把当前登录收录 / 更新进账号表（同 `status`）。
    fn quota_context(&self, account_id: &str) -> Result<quota::QuotaContext, AppError> {
        let current = self.status()?.current_account_id;
        let cached = {
            let store = self.lock();
            store
                .accounts
                .get(account_id)
                .ok_or_else(|| account_not_found(account_id))?
                .quota
                .clone()
        };
        let current = current.as_deref() == Some(account_id);
        // 企业号（`.info` 带 `enterpriseId`）的额度走企业接口（同 WorkBuddy `billing()`）
        let enterprise = current
            && live_account(&self.paths)
                .is_some_and(|account| plain(account.get("enterpriseId")).is_some());
        Ok(quota::QuotaContext {
            cached,
            current,
            running: current && (self.running)(),
            enterprise,
            discovery: self.paths.wbipc_discovery.clone(),
        })
    }

    /// 把查到的额度记进账号表。查询期间 WorkBuddy 换了号（当前登录已经不是它）就不记，返回 false。
    fn save_quota(
        &self,
        account_id: &str,
        snapshot: WorkBuddyQuotaSnapshot,
    ) -> Result<bool, AppError> {
        let mut store = self.lock();
        let still_current = matches!(
            self.read_live(),
            Ok(LiveLogin::Known { ref identity, .. }) if identity.id == account_id
        );
        let Some(account) = store.accounts.get_mut(account_id) else {
            return Ok(false);
        };
        if !still_current {
            return Ok(false);
        }
        account.quota = Some(snapshot);
        self.persist(&store)?;
        Ok(true)
    }

    fn stash_unrecognized(&self, bundle: &Bundle) -> Result<(), AppError> {
        let content = serde_json::to_vec_pretty(&serde_json::json!({
            "bundle": bundle,
            "saved_at": chrono::Utc::now().timestamp_millis(),
        }))
        .map_err(|source| AppError::JsonSerialize { source })?;
        crate::config::atomic_write_private(&self.data_dir.join(STASH_FILENAME), &content)
    }

    fn persist(&self, store: &StoreFile) -> Result<(), AppError> {
        if let Some(error) = &store.load_error {
            return Err(AppError::Config(error.clone()));
        }
        let snapshot = StoreFile {
            version: 1,
            accounts: store.accounts.clone(),
            dismissed: store.dismissed.clone(),
            load_error: None,
        };
        let content = serde_json::to_vec_pretty(&snapshot)
            .map_err(|source| AppError::JsonSerialize { source })?;
        crate::config::atomic_write_private(&self.data_dir.join(STORE_FILENAME), &content)
    }
}

/// 把识别出的当前登录并进账号表。返回它的 id 和账号表是否真的变了（变了才需要落盘）。
/// `import_dismissed` 为 false 时，用户删过的号不会被自动加回来；切换/收录等明确意愿为 true。
fn absorb_known(
    store: &mut StoreFile,
    bundle: Bundle,
    identity: Identity,
    import_dismissed: bool,
) -> (Option<String>, bool) {
    let id = identity.id.clone();
    if let Some(existing) = store.accounts.get(&id) {
        // 已收录：只有快照或明文字段真的变了才算「变化」，避免每次轮询都写盘
        let unchanged = existing.bundle == bundle
            && (identity.kind.is_none() || existing.kind == identity.kind)
            && (identity.nickname.is_none() || existing.nickname == identity.nickname)
            && (identity.plan.is_none() || existing.plan == identity.plan)
            && existing.expires_at == identity.expires_at
            && existing.refresh_expires_at == identity.refresh_expires_at;
        if unchanged {
            return (Some(id), false);
        }
        upsert(store, bundle, identity);
        return (Some(id), true);
    }
    if store.dismissed.contains(&id) && !import_dismissed {
        return (None, false);
    }
    store.dismissed.remove(&id);
    upsert(store, bundle, identity);
    (Some(id), true)
}

fn upsert(store: &mut StoreFile, bundle: Bundle, identity: Identity) -> WorkBuddyAccount {
    let now = chrono::Utc::now().timestamp();
    let entry = store
        .accounts
        .entry(identity.id.clone())
        .or_insert_with(|| AccountData {
            id: identity.id.clone(),
            kind: None,
            nickname: None,
            plan: None,
            expires_at: None,
            refresh_expires_at: None,
            bundle: bundle.clone(),
            added_at: now,
            captured_at: now,
            quota: None,
        });
    entry.bundle = bundle;
    entry.captured_at = now;
    // 新会话里加密了的字段读不出来时保留旧值
    if identity.kind.is_some() {
        entry.kind = identity.kind;
    }
    if identity.nickname.is_some() {
        entry.nickname = identity.nickname;
    }
    // 画像暂时读不到时保留旧版型
    if identity.plan.is_some() {
        entry.plan = identity.plan;
    }
    entry.expires_at = identity.expires_at;
    entry.refresh_expires_at = identity.refresh_expires_at;
    WorkBuddyAccount::from(&*entry)
}

fn sorted_accounts(store: &StoreFile) -> Vec<WorkBuddyAccount> {
    let mut accounts: Vec<WorkBuddyAccount> = store
        .accounts
        .values()
        .map(WorkBuddyAccount::from)
        .collect();
    accounts.sort_by_key(|account| account.added_at);
    accounts
}

fn account_not_found(account_id: &str) -> AppError {
    AppError::Message(format!("找不到这个 WorkBuddy 账号: {account_id}"))
}

#[cfg(test)]
mod tests;
