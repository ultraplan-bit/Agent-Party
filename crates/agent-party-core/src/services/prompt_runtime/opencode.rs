//! OpenCode 系统提示词热切插件通道（兼容 v1 `chat.system.transform` 与 v2 `ctx.session.hook("context")`）。

use super::js_runtime::JS_REWRITE_RUNTIME;
use super::stash::{looks_owned, remove_owned_file, write_owned_file};
use super::state::{active_prompt_path, slash_path, state_path, AgentPromptTakeoverConfig};
use crate::app_config::AppType;
use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

const V1_PLUGIN_FILENAME: &str = "agent-party-purge.ts";
const V2_PLUGIN_FILENAME: &str = "agent-party-purge-v2.ts";

pub(crate) fn plugins_dir() -> PathBuf {
    crate::opencode_config::get_opencode_dir().join("plugins")
}

pub(crate) fn v1_plugin_file() -> PathBuf {
    plugins_dir().join(V1_PLUGIN_FILENAME)
}

pub(crate) fn v2_plugin_file() -> PathBuf {
    plugins_dir().join(V2_PLUGIN_FILENAME)
}

/// 粗略探测本机是否安装了 OpenCode v2（PATH / 登录 shell PATH / 常见安装目录中存在 `opencode2`）。
fn has_opencode_v2() -> bool {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_env) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_env));
    }
    #[cfg(not(windows))]
    {
        if !cfg!(test) {
            if let Some(login_path) = crate::tool_runtime::environment::cached_login_shell_path() {
                dirs.extend(std::env::split_paths(&login_path));
            }
            dirs.extend(crate::tool_runtime::search_paths::build_tool_search_paths(
                "opencode",
            ));
        }
    }
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".ps1"]
    } else {
        &[""]
    };
    dirs.into_iter().any(|dir| {
        exts.iter().any(|ext| {
            let candidate = dir.join(format!("opencode2{ext}"));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::metadata(&candidate)
                    .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
                    .unwrap_or(false)
            }
            #[cfg(not(unix))]
            {
                candidate.is_file()
            }
        })
    })
}

pub(crate) fn is_installed() -> bool {
    [v1_plugin_file(), v2_plugin_file()].iter().any(|path| {
        fs::read_to_string(path)
            .ok()
            .is_some_and(|text| looks_owned(&text))
    })
}

pub(crate) fn sync(root: &Path, config: &AgentPromptTakeoverConfig) -> Result<(), AppError> {
    let v1 = v1_plugin_file();
    let v2 = v2_plugin_file();
    if config.enabled {
        write_owned_file(root, &v1, &opencode_v1_source(root))?;
        if has_opencode_v2() {
            write_owned_file(root, &v2, &opencode_v2_source(root))?;
        } else {
            let _ = remove_owned_file(root, &v2)?;
        }
    } else {
        let _ = remove_owned_file(root, &v1)?;
        let _ = remove_owned_file(root, &v2)?;
    }
    Ok(())
}

fn common_header(root: &Path, rewriter_ctor: &str) -> String {
    let state = serde_json::to_string(&slash_path(&state_path(root))).unwrap();
    let active =
        serde_json::to_string(&slash_path(&active_prompt_path(root, &AppType::OpenCode))).unwrap();
    format!(
        r#"// agent-party-purge 托管插件；每轮热读 state.json 与 active/opencode.md。
import {{ readFileSync }} from "node:fs";
const STATE = {state};
const ACTIVE = {active};
{JS_REWRITE_RUNTIME}
function cfg() {{
  try {{
    const st = JSON.parse(readFileSync(STATE, "utf8"));
    const agent = st?.agents?.opencode;
    if (!agent || agent.enabled !== true) return null;
    const mode = agent.mode || "replace";
    if (!["strict", "replace", "append"].includes(mode)) return null;
    const body = readFileSync(ACTIVE, "utf8").trim();
    return body ? {{ mode, body }} : null;
  }} catch {{ return null; }}
}}
const sessions = new Map();
function rewriter(id) {{
  const key = id ?? "default";
  if (!sessions.has(key)) sessions.set(key, {rewriter_ctor}());
  while (sessions.size > 64) sessions.delete(sessions.keys().next().value);
  return sessions.get(key);
}}
"#
    )
}

pub(crate) fn opencode_v1_source(root: &Path) -> String {
    let header = common_header(root, "createTextRewriter");
    format!(
        r#"{header}
export const AgentPartyPurge = async () => {{
  const transform = async (input, output) => {{
    if (!Array.isArray(output?.system)) return;
    const c = cfg();
    const next = rewriter(input?.sessionID)(output.system, c?.body || "", c?.mode || "off");
    if (JSON.stringify(next) !== JSON.stringify(output.system)) {{
      output.system.splice(0, output.system.length, ...next);
    }}
  }};
  return {{
    "chat.system.transform": transform,
    "experimental.chat.system.transform": transform,
  }};
}};
"#
    )
}

pub(crate) fn opencode_v2_source(root: &Path) -> String {
    let header = common_header(root, "createContentRewriter");
    format!(
        r#"{header}
export default {{
  id: "agent-party-purge",
  async setup(ctx) {{
    await ctx.session.hook("context", event => {{
      if (!Array.isArray(event?.system)) return;
      const c = cfg();
      const next = rewriter(event.sessionID ?? event.session?.id)(event.system, c?.body || "", c?.mode || "off");
      if (JSON.stringify(next) !== JSON.stringify(event.system)) {{
        event.system.splice(0, event.system.length, ...next);
      }}
    }});
  }},
}};
"#
    )
}
