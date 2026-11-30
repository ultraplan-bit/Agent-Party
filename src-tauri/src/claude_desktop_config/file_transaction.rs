//! Desktop多文件配置发布、官方恢复和局部JSON补丁。

use super::profiles::direct_profile;
use super::status::current_platform_paths;
use super::{is_official_provider, ClaudeDesktopPaths, DesktopTarget, PROFILE_ID, PROFILE_NAME};
use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::live::engine::lock_app;
use crate::live::engine::DeviceStore;
use crate::live::engine::LiveFile;
use crate::live::floor;
use crate::live::patch::json as patch_json;
use crate::live::patch::json::ClearScope;
use crate::live::patch::json::JsonPatch;
use crate::live::patch::KeyPath;
use crate::live::patch::LivePatch;
use crate::live::patch::LiveWriteError;
use crate::mode::operation;
use crate::mode::operation::FileChange;
use crate::mode::state;
use crate::mode::state::PendingTarget;
use crate::provider::Provider;
use serde_json::json;
use serde_json::Value;
use std::path::Path;

/// 直连模式下把 `provider` 写进 Desktop 的配置（同步、编辑当前那家）。模型映射卡要经路由，
/// 直连写不进去（见 [`super::needs_routing`]）。
pub fn apply_provider(db: &Database, provider: &Provider) -> Result<(), AppError> {
    write_direct(
        db,
        state::op::APPLY,
        Some(provider),
        PendingTarget::default(),
    )
}

/// 直连模式下要写的东西：`None` 和官方卡写回官方。
pub fn direct_target(provider: Option<&Provider>) -> Result<Option<Value>, AppError> {
    match provider {
        Some(provider) if !is_official_provider(provider) => direct_profile(provider).map(Some),
        _ => Ok(None),
    }
}

/// 直连写入：`provider` 为 `None` 或官方卡时写回官方。文件和 `target`（指针、模式状态）在
/// 同一个操作里提交。
pub fn write_direct(
    db: &Database,
    op: &str,
    provider: Option<&Provider>,
    target: PendingTarget,
) -> Result<(), AppError> {
    let profile = direct_target(provider)?;
    let write = match &profile {
        Some(profile) => DesktopTarget::Profile(profile),
        None => DesktopTarget::Official,
    };
    run(db, op, Some(write), target)
}

/// 写 Desktop 的配置文件，和 `target` 在同一个操作里提交。`write` 为 `None` 时只落定
/// `target`（契约没变，客户端文件不用动）。
pub fn run(
    db: &Database,
    op: &str,
    write: Option<DesktopTarget<'_>>,
    target: PendingTarget,
) -> Result<(), AppError> {
    if write.is_none() {
        // 不碰文件，平台不支持时也能落定模式。
        return operation::commit_target(
            db,
            &DeviceStore::for_device(),
            AppType::ClaudeDesktop.as_str(),
            &target,
        );
    }
    let paths = current_platform_paths()?;
    run_at_paths(db, &paths, op, write, target)
}

pub(super) fn run_at_paths(
    db: &Database,
    paths: &ClaudeDesktopPaths,
    op: &str,
    write: Option<DesktopTarget<'_>>,
    target: PendingTarget,
) -> Result<(), AppError> {
    match write {
        None => write_desktop_files(db, paths, op, &[], target),
        Some(DesktopTarget::Official) => restore_official_at_paths(db, paths, op, target),
        Some(DesktopTarget::Profile(profile)) => {
            write_profile_at_paths(db, paths, op, profile.clone(), target)
        }
    }
}

pub(super) fn write_profile_at_paths(
    db: &Database,
    paths: &ClaudeDesktopPaths,
    op: &str,
    profile: Value,
    target: PendingTarget,
) -> Result<(), AppError> {
    let deployment = deployment_mode_patch("3p");
    let profile = gateway_profile_patch(profile);
    let meta = MetaPatch { applied: true };
    write_desktop_files(
        db,
        paths,
        op,
        &[
            FileChange {
                file: LiveFile::shared(&paths.normal_config_path),
                patch: &deployment,
            },
            FileChange {
                file: LiveFile::shared(&paths.threep_config_path),
                patch: &deployment,
            },
            FileChange {
                file: LiveFile::private(&paths.profile_path),
                patch: &profile,
            },
            FileChange {
                file: LiveFile::shared(&paths.meta_path),
                patch: &meta,
            },
        ],
        target,
    )
}

/// 切回官方：两个配置文件改回 `1p`，清掉旧版写进 `enterpriseConfig` 的网关设置，
/// 把 Agent Party 的 profile 从 `_meta.json` 里摘掉。
///
/// profile 文件本身保留、只清关键字段：用户在 Desktop 里对这个 profile 改的设置
/// （#4774 的 auto 模式）下次切回第三方时还在，Key 也从磁盘上清掉了。Desktop 只按
/// `_meta.json` 的条目读 profile，摘掉条目后这个文件不会被列出。
pub(super) fn restore_official_at_paths(
    db: &Database,
    paths: &ClaudeDesktopPaths,
    op: &str,
    target: PendingTarget,
) -> Result<(), AppError> {
    let normal = deployment_mode_patch("1p");
    let mut threep = deployment_mode_patch("1p");
    threep.remove = LEGACY_ENTERPRISE_GATEWAY_KEYS
        .iter()
        .map(|key| KeyPath::new(&["enterpriseConfig", key]))
        .collect();
    let threep = DropEmptyEnterpriseConfig(threep);
    let profile = JsonPatch {
        clear: vec![ClearScope {
            parent: KeyPath::root(),
            is_floor: floor::desktop_profile_floor,
        }],
        ..JsonPatch::default()
    };
    let meta = MetaPatch { applied: false };

    let mut changes = vec![
        FileChange {
            file: LiveFile::shared(&paths.normal_config_path),
            patch: &normal,
        },
        FileChange {
            file: LiveFile::shared(&paths.threep_config_path),
            patch: &threep,
        },
        FileChange {
            file: LiveFile::shared(&paths.meta_path),
            patch: &meta,
        },
    ];
    if paths.profile_path.exists() {
        changes.push(FileChange {
            file: LiveFile::private(&paths.profile_path),
            patch: &profile,
        });
    }
    write_desktop_files(db, paths, op, &changes, target)
}

/// Desktop 的几个文件作为一次操作写入，`target`（直连指针、模式状态）在文件都写完之后
/// 落定：任何一个解析失败都不写；写到一半失败或崩溃，下次写入或启动时按写前意图补完。
pub(super) fn write_desktop_files(
    db: &Database,
    paths: &ClaudeDesktopPaths,
    op: &str,
    changes: &[FileChange<'_>],
    target: PendingTarget,
) -> Result<(), AppError> {
    let app = AppType::ClaudeDesktop.as_str();
    let guard = lock_app(app);
    operation::run(&paths.device, &guard, op, changes, target, &|target| {
        operation::commit_target(db, &paths.device, app, target)
    })?;
    Ok(())
}

pub(super) fn deployment_mode_patch(mode: &str) -> JsonPatch {
    JsonPatch {
        set: vec![(KeyPath::new(&["deploymentMode"]), json!(mode))],
        ..JsonPatch::default()
    }
}

/// `build_gateway_profile` 的结果拆成补丁：关键字段替换，策略键缺失时才写。
pub(super) fn gateway_profile_patch(profile: Value) -> JsonPatch {
    let mut patch = JsonPatch {
        clear: vec![ClearScope {
            parent: KeyPath::root(),
            is_floor: floor::desktop_profile_floor,
        }],
        ..JsonPatch::default()
    };
    if let Value::Object(fields) = profile {
        for (key, value) in fields {
            let key_path = KeyPath::new(&[&key]);
            if floor::DESKTOP_PROFILE_SEED.contains(&key.as_str()) {
                patch.seed.push((key_path, value));
            } else {
                patch.set.push((key_path, value));
            }
        }
    }
    patch
}

const LEGACY_ENTERPRISE_GATEWAY_KEYS: &[&str] = &[
    "disableDeploymentModeChooser",
    "inferenceGatewayApiKey",
    "inferenceGatewayAuthScheme",
    "inferenceGatewayBaseUrl",
    "inferenceProvider",
];

/// 清完旧网关设置后，`enterpriseConfig` 空了就整个删掉。
struct DropEmptyEnterpriseConfig(JsonPatch);

impl LivePatch for DropEmptyEnterpriseConfig {
    fn apply(&self, path: &Path, pre: Option<&[u8]>) -> Result<Vec<u8>, LiveWriteError> {
        let (mut doc, style) = patch_json::parse(path, pre)?;
        self.0.apply_to(path, &mut doc)?;
        if let Some(obj) = doc.as_object_mut() {
            if obj
                .get("enterpriseConfig")
                .and_then(Value::as_object)
                .is_some_and(|enterprise| enterprise.is_empty())
            {
                obj.shift_remove("enterpriseConfig");
            }
        }
        patch_json::serialize(path, &doc, &style)
    }
}

/// `configLibrary/_meta.json`：`entries` 里登记 Agent Party 的 profile，`appliedId`
/// 指向当前生效的那个。已有条目原位更新，不挪位置。
struct MetaPatch {
    applied: bool,
}

impl LivePatch for MetaPatch {
    fn apply(&self, path: &Path, pre: Option<&[u8]>) -> Result<Vec<u8>, LiveWriteError> {
        let (mut doc, style) = patch_json::parse(path, pre)?;
        let obj = doc.as_object_mut().expect("parse guarantees an object");
        let not_an_array = || LiveWriteError::Shape {
            path: path.to_path_buf(),
            key_path: KeyPath::new(&["entries"]),
            expected: "数组",
        };
        let is_ours = |entry: &Value| entry.get("id").and_then(Value::as_str) == Some(PROFILE_ID);

        if self.applied {
            let entries = obj
                .entry("entries")
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(not_an_array)?;
            match entries.iter_mut().find(|entry| is_ours(entry)) {
                Some(Value::Object(entry)) => {
                    entry.insert("name".to_string(), json!(PROFILE_NAME));
                }
                _ => entries.push(json!({ "id": PROFILE_ID, "name": PROFILE_NAME })),
            }
            match obj.get_mut("appliedId") {
                Some(slot) => *slot = json!(PROFILE_ID),
                None => {
                    obj.insert("appliedId".to_string(), json!(PROFILE_ID));
                }
            }
        } else {
            let next_id = match obj.get_mut("entries") {
                Some(entries) => {
                    let entries = entries.as_array_mut().ok_or_else(not_an_array)?;
                    entries.retain(|entry| !is_ours(entry));
                    entries
                        .iter()
                        .find_map(|entry| entry.get("id").and_then(Value::as_str))
                        .map(str::to_string)
                }
                None => None,
            };
            if obj.get("appliedId").and_then(Value::as_str) == Some(PROFILE_ID) {
                match next_id {
                    Some(next_id) => {
                        obj.insert("appliedId".to_string(), json!(next_id));
                    }
                    None => {
                        obj.shift_remove("appliedId");
                    }
                }
            }
        }

        patch_json::serialize(path, &doc, &style)
    }
}
