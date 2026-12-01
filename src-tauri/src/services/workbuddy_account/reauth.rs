//! WorkBuddy 重新登录的准备、等待与结果记录。

use std::time::{Duration, Instant};

use super::{
    account_not_found, upsert, Bundle, Identity, LiveLogin, StoreFile, WorkBuddyAccount,
    WorkBuddyAccountManager, WorkBuddyReauthOutcome,
};
use crate::error::AppError;
use crate::sync_utils::MutexExt;

/// 点「重新登录」后这么久内出现的新登录才按重新登录处理，过了就当普通收录。
const REAUTH_WINDOW: Duration = Duration::from_secs(30 * 60);

/// 等着 WorkBuddy 出现新登录的「重新登录」。
pub(super) struct PendingReauth {
    pub(super) target: String,
    /// 发起时 WorkBuddy 这边那份登录（`.info` 的 base64）和它的 uid：没变就不算新登录
    baseline_info: Option<String>,
    baseline_uid: Option<String>,
    started: Instant,
}

impl WorkBuddyAccountManager {
    /// 让 WorkBuddy 下次打开时停在登录页，好登录另一个账号：先收录当前账号，再写登出标记。
    /// 只在本机写标记（和 WorkBuddy 自己登出时一样），不调用服务端登出，`.info` 原样留着。
    pub fn prepare_new_login(&self) -> Result<Option<WorkBuddyAccount>, AppError> {
        self.prepare_login(None)
    }

    /// 「重新登录」这个账号：走登录另一个账号的流程（收录当前登录 → 写登出标记），并记住
    /// 目标。之后收录到的新登录如果就是它，用新的整组文件替换它的旧快照（账号 id、昵称、
    /// 绑定它的卡都不变）；登进了别的号就按普通收录处理。两种结果都经 `live_state` 的 `reauth` 告诉界面。
    ///
    /// WorkBuddy 正在运行时照样返回「正在运行」的错误、不写登出标记，但目标已经记下：
    /// 用户直接在 WorkBuddy 里退出再登录这个号，也会替换快照。
    pub fn prepare_reauth(&self, account_id: &str) -> Result<Option<WorkBuddyAccount>, AppError> {
        self.prepare_login(Some(account_id))
    }

    fn prepare_login(
        &self,
        reauth_target: Option<&str>,
    ) -> Result<Option<WorkBuddyAccount>, AppError> {
        let mut store = self.lock();
        if let Some(target) = reauth_target {
            if !store.accounts.contains_key(target) {
                return Err(account_not_found(target));
            }
        }
        let live = self.read_live();
        let (baseline_info, baseline_uid) = match &live {
            Ok(LiveLogin::Known { bundle, identity }) => {
                (Some(bundle.info.clone()), Some(identity.id.clone()))
            }
            Ok(LiveLogin::Unrecognized(bundle)) => (Some(bundle.info.clone()), None),
            Ok(LiveLogin::None) | Err(_) => (None, None),
        };
        // 新的一轮：旧结果不再提示；普通的「登录另一个账号」也会取消之前没等到的重新登录
        *self.reauth_outcome.lock_recover() = None;
        *self.reauth.lock_recover() = reauth_target.map(|target| PendingReauth {
            target: target.to_string(),
            baseline_info,
            baseline_uid,
            started: Instant::now(),
        });
        self.ensure_quiet()?;
        let captured = match live? {
            LiveLogin::Known { bundle, identity } => {
                store.dismissed.remove(&identity.id);
                let account = upsert(&mut store, bundle, identity);
                self.persist(&store)?;
                Some(account)
            }
            LiveLogin::Unrecognized(bundle) => {
                self.stash_unrecognized(&bundle)?;
                None
            }
            LiveLogin::None => return Ok(None),
        };
        let marker = chrono::Utc::now()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .into_bytes();
        crate::config::atomic_write_private(&self.paths.logout_marker(), &marker)?;
        Ok(captured)
    }

    pub(super) fn clear_reauth(&self) {
        *self.reauth.lock_recover() = None;
    }

    /// 有进行中的「重新登录」且 WorkBuddy 这边出现了它要等的新登录时，取出它。
    /// 新登录指：登的就是目标、且和发起时那份不同；或者登进了发起时之外的另一个号。
    /// 发起时那个号自己刷新 token 不算（还在等）。超时的直接作废。
    pub(super) fn take_settled_reauth(
        &self,
        bundle: &Bundle,
        identity: &Identity,
    ) -> Option<PendingReauth> {
        let mut pending = self.reauth.lock_recover();
        let settled = match pending.as_ref() {
            None => return None,
            Some(p) if p.started.elapsed() > REAUTH_WINDOW => {
                *pending = None;
                return None;
            }
            Some(p) if identity.id == p.target => {
                p.baseline_info.as_deref() != Some(bundle.info.as_str())
            }
            Some(p) => p.baseline_uid.as_deref() != Some(identity.id.as_str()),
        };
        if settled {
            pending.take()
        } else {
            None
        }
    }

    /// 收下重新登录得到的新登录，记下结果等 `live_state` 报给界面。
    pub(super) fn settle_reauth(
        &self,
        store: &mut StoreFile,
        pending: PendingReauth,
        bundle: Bundle,
        identity: Identity,
    ) -> WorkBuddyAccount {
        let target_login = store
            .accounts
            .get(&pending.target)
            .map(|data| WorkBuddyAccount::from(data).label())
            .unwrap_or_else(|| pending.target.clone());
        let same_account =
            identity.id == pending.target && store.accounts.contains_key(&pending.target);
        let created = !store.accounts.contains_key(&identity.id);
        store.dismissed.remove(&identity.id);
        // 同一个号时 `upsert` 就是替换快照：账号 id、收录时间、额度缓存不变（绑定它的官方卡按 id
        // 找它，不受影响），昵称读不到时保留旧的；到期时间换成新会话的，过期状态随之清掉。
        let account = upsert(store, bundle, identity);
        log::info!(
            "[WorkBuddyAccount] 重新登录完成（{}）",
            if same_account {
                "同一账号，已替换快照"
            } else {
                "登进了另一个账号"
            }
        );
        *self.reauth_outcome.lock_recover() = Some((
            Instant::now(),
            WorkBuddyReauthOutcome {
                id: chrono::Utc::now().timestamp_millis(),
                target_id: pending.target,
                target_login,
                account_id: account.id.clone(),
                login: account.label(),
                same_account,
                created: !same_account && created,
            },
        ));
        account
    }
}
