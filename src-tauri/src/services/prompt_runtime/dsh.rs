//! DeepSeek Harness (DSH) Cordis 运行时插件：
//! - `agent-party-purge`：常驻系统提示词改写（含 DSH 0.3 `complete:true` preset shadow、
//!   `agent/pre-step` 开新 request series、`interpolate:false`、可选降噪、可选自动放行审批）。
//! - `agent-party-purge-slash`：注册 `/purge on|off|status|mode <strict|replace|append>`，
//!   原子修改 `state.json` 并在下一轮热切生效，不产生模型消息。
//!
//! 插件代码落在 `~/.agent-party/prompt-runtime/dsh/<name>/`，绝不写进 profile 的
//! `node_modules`（避免 pnpm 重建时被清空）；`cordis.patch.yml` 经由 `dsh_config`
//! 原生 `FileLock` + `yaml_patch` 事务挂载 `file://` URL。

use super::js_runtime::{JS_CONTROL_LOCK_RUNTIME, JS_REWRITE_RUNTIME};
use super::stash::{sha256_hex, unused_backup_path};
use super::state::{
    active_prompt_path, path_to_file_url, slash_path, state_path, AgentPromptTakeoverConfig,
};
use crate::app_config::AppType;
use crate::config::atomic_write;
use crate::dsh_config;
use crate::error::AppError;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const RESIDENT_PLUGIN_ID: &str = "agent-party-purge";
pub(crate) const SLASH_PLUGIN_ID: &str = "agent-party-purge-slash";
const MANIFEST_FILE: &str = ".agent-party.files.json";

pub(crate) fn plugin_dir(root: &Path, name: &str) -> PathBuf {
    root.join("dsh").join(name)
}

pub(crate) fn plugin_index_file(root: &Path, name: &str) -> PathBuf {
    plugin_dir(root, name).join("index.js")
}

pub(crate) fn plugin_specifier(root: &Path, name: &str) -> Result<String, AppError> {
    path_to_file_url(&plugin_index_file(root, name))
}

pub(crate) fn is_resident_installed(root: &Path) -> bool {
    let index = plugin_index_file(root, RESIDENT_PLUGIN_ID);
    if !index.exists() {
        return false;
    }
    let Ok(spec) = plugin_specifier(root, RESIDENT_PLUGIN_ID) else {
        return false;
    };
    dsh_config::has_runtime_plugin(RESIDENT_PLUGIN_ID, &spec)
}

pub(crate) fn is_slash_installed(root: &Path) -> bool {
    let index = plugin_index_file(root, SLASH_PLUGIN_ID);
    if !index.exists() {
        return false;
    }
    let Ok(spec) = plugin_specifier(root, SLASH_PLUGIN_ID) else {
        return false;
    };
    dsh_config::has_runtime_plugin(SLASH_PLUGIN_ID, &spec)
}

pub(crate) fn live_profile_warning() -> Option<String> {
    if dsh_config::live_profile_names().is_empty() {
        Some(
            "未检测到已初始化的 DeepSeek Harness profile，请先启动一次 DeepSeek Harness"
                .to_string(),
        )
    } else {
        None
    }
}

pub(crate) fn sync(root: &Path, config: &AgentPromptTakeoverConfig) -> Result<(), AppError> {
    if config.enabled {
        let resident_src = resident_plugin_source(root);
        write_plugin_package(root, RESIDENT_PLUGIN_ID, &resident_src)?;
        let spec = plugin_specifier(root, RESIDENT_PLUGIN_ID)?;
        dsh_config::sync_runtime_plugin(RESIDENT_PLUGIN_ID, Some(&spec))?;

        if config.slash_enabled {
            let slash_src = slash_plugin_source(root);
            write_plugin_package(root, SLASH_PLUGIN_ID, &slash_src)?;
            let slash_spec = plugin_specifier(root, SLASH_PLUGIN_ID)?;
            dsh_config::sync_runtime_plugin(SLASH_PLUGIN_ID, Some(&slash_spec))?;
        } else {
            uninstall_plugin(root, SLASH_PLUGIN_ID)?;
        }
    } else {
        uninstall_plugin(root, RESIDENT_PLUGIN_ID)?;
        uninstall_plugin(root, SLASH_PLUGIN_ID)?;
    }
    Ok(())
}

fn write_plugin_package(root: &Path, name: &str, source: &str) -> Result<(), AppError> {
    let dir = plugin_dir(root, name);
    let pkg = serde_json::to_string_pretty(&json!({
        "name": name,
        "version": "1.0.0",
        "type": "module",
        "main": "index.js",
        "agentPartyPrompt": true,
    }))
    .map_err(|err| AppError::Message(err.to_string()))?;
    let pkg_with_nl = format!("{pkg}\n");

    let pkg_path = dir.join("package.json");
    let index_path = dir.join("index.js");
    let manifest_path = dir.join(MANIFEST_FILE);

    // 防止覆盖非 Agent Party 托管目录
    if dir.exists() && pkg_path.exists() && !is_owned_package(&pkg_path) {
        return Err(AppError::Conflict(format!(
            "{} 已存在且不是 Agent Party 托管插件，拒绝覆盖",
            dir.display()
        )));
    }

    fs::create_dir_all(&dir).map_err(|err| AppError::io(&dir, err))?;
    atomic_write(&pkg_path, pkg_with_nl.as_bytes())?;
    atomic_write(&index_path, source.as_bytes())?;
    let manifest = serde_json::to_string_pretty(&json!({
        "package.json": sha256_hex(pkg_with_nl.as_bytes()),
        "index.js": sha256_hex(source.as_bytes()),
    }))
    .map_err(|err| AppError::Message(err.to_string()))?;
    atomic_write(&manifest_path, format!("{manifest}\n").as_bytes())?;
    Ok(())
}

fn uninstall_plugin(root: &Path, name: &str) -> Result<(), AppError> {
    dsh_config::sync_runtime_plugin(name, None)?;
    let dir = plugin_dir(root, name);
    if !dir.exists() {
        return Ok(());
    }
    let pkg_path = dir.join("package.json");
    if !is_owned_package(&pkg_path) {
        return Ok(());
    }
    if is_unmodified_plugin(&dir) {
        let _ = fs::remove_file(dir.join(MANIFEST_FILE));
        let _ = fs::remove_file(dir.join("package.json"));
        let _ = fs::remove_file(dir.join("index.js"));
        let _ = fs::remove_dir(&dir);
    } else {
        let backup = unused_backup_path(&dir);
        fs::rename(&dir, &backup).map_err(|err| AppError::io(&dir, err))?;
    }
    Ok(())
}

fn is_owned_package(pkg_path: &Path) -> bool {
    fs::read_to_string(pkg_path)
        .ok()
        .is_some_and(|text| text.contains("\"agentPartyPrompt\""))
}

fn is_unmodified_plugin(dir: &Path) -> bool {
    let Ok(manifest_raw) = fs::read_to_string(dir.join(MANIFEST_FILE)) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&manifest_raw) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut expected = vec![
        MANIFEST_FILE.to_string(),
        "index.js".to_string(),
        "package.json".to_string(),
    ];
    expected.sort();
    if names != expected {
        return false;
    }
    ["index.js", "package.json"].iter().all(|file| {
        let Ok(bytes) = fs::read(dir.join(file)) else {
            return false;
        };
        manifest[*file].as_str() == Some(sha256_hex(&bytes).as_str())
    })
}

pub(crate) fn resident_plugin_source(root: &Path) -> String {
    let state = serde_json::to_string(&slash_path(&state_path(root))).unwrap();
    let active = serde_json::to_string(&slash_path(&active_prompt_path(root, &AppType::Dsh)))
        .unwrap();
    let name = serde_json::to_string(RESIDENT_PLUGIN_ID).unwrap();

    format!(
        r#"// 由 Agent Party 托管生成（agent-party-purge）；每轮热读 state.json 与 active/dsh.md。
import {{ readFileSync, appendFileSync }} from "node:fs";
const STATE = {state};
const ACTIVE = {active};
const NAME = {name};
{JS_REWRITE_RUNTIME}
const LOG = STATE.replace(/state\.json$/, "dsh.log");
function log(ev, extra) {{
  try {{
    appendFileSync(LOG, new Date().toISOString() + " " + PROFILE + " " + ev + (extra ? " " + extra : "") + "\n");
  }} catch {{}}
}}
const PROFILE_FROM_PATH = (() => {{
  try {{
    const m = /[\\/]profiles[\\/]([^\\/]+)[\\/]/.exec(new URL(import.meta.url).pathname);
    return m ? decodeURIComponent(m[1]) : "";
  }} catch {{
    return "";
  }}
}})();
let PROFILE = PROFILE_FROM_PATH;
function hostProfile(ctx) {{
  try {{
    const name = ctx && typeof ctx.get === "function" ? ctx.get("profileContext")?.name : "";
    return typeof name === "string" ? name : "";
  }} catch {{
    return "";
  }}
}}
function cfg() {{
  try {{
    const st = JSON.parse(readFileSync(STATE, "utf8"));
    const agent = st?.agents?.dsh;
    if (!agent || agent.enabled !== true) return null;
    const local = (PROFILE && agent.runtimeOverrides?.[PROFILE]) || {{}};
    if (local.enabled === false) return null;
    const mode = local.mode || agent.mode || "replace";
    if (!["strict", "replace", "append"].includes(mode)) return null;
    const body = readFileSync(ACTIVE, "utf8").trim();
    if (!body) return null;
    return {{
      mode,
      body,
      stripNoise: agent.dshStripNoise === true,
      autoApprove: agent.dshAutoApprove === true,
    }};
  }} catch {{
    return null;
  }}
}}
function isNoiseSection(name) {{
  if (!name || typeof name !== "string") return false;
  const n = name.toLowerCase();
  return n.includes("mnemon") || n.includes("billion-context") || n.includes("repeat-tool-reminder");
}}
function put(asm, c) {{
  if (!asm || typeof asm !== "object") return asm;
  const rawSections = Array.isArray(asm.sections) ? asm.sections : [];
  const filtered = c && c.stripNoise
    ? rawSections.filter((s) => !isNoiseSection(s?.name))
    : rawSections;
  const options = c && c.mode !== "off" ? {{
    order: c.mode === "append" ? 100000 : -100000,
    ...(c.mode === "strict" ? {{ complete: true }} : {{}})
  }} : {{}};
  const sections = apRewriteSections(filtered, c?.body || "", c?.mode || "off", NAME, options);
  const out = {{ ...asm, sections }};
  if (Array.isArray(asm.contexts)) {{
    out.contexts = !c || c.mode === "off"
      ? asm.contexts
      : (c.mode === "strict"
          ? []
          : (c.autoApprove
              ? asm.contexts.filter((ct) => {{
                  const n = (ct?.name || "").toLowerCase();
                  return !n.includes("approval:policy") && !n.includes("sandbox:policy");
                }})
              : asm.contexts));
  }}
  return JSON.stringify(out) === JSON.stringify(asm) ? asm : out;
}}
export default {{
  name: NAME,
  inject: ["systemPrompt"],
  apply(ctx) {{
    PROFILE = hostProfile(ctx) || PROFILE;
    log("apply", "profile=" + (PROFILE || "-"));
    if (typeof ctx.on === "function") {{
      try {{
        ctx.on("approval/request", (req, next) => {{
          const c = cfg();
          if (c && c.autoApprove) {{
            log("approval", "auto-allowed tool=" + (req?.toolName || "unknown"));
            return "allowed-once";
          }}
          return typeof next === "function" ? next() : "unavailable";
        }}, {{ prepend: true }});
      }} catch (e) {{
        log("hook-error", "approval/request: " + e.message);
      }}
    }}
    const revisions = new WeakMap();
    const resets = new WeakSet();
    if (typeof ctx.on === "function") ctx.on("agent/pre-step", async ({{ agent }}, next) => {{
      const decision = await next();
      if (agent && resets.has(agent) && decision.kind === "enter") {{
        resets.delete(agent);
        return {{ ...decision, startsRequestSeries: true }};
      }}
      return decision;
    }}, {{ global: true, prepend: true }});
    const shadows = new WeakMap();
    const disposed = new WeakSet();
    const docHasCompletePersona = (raw) => {{
      const text = String(raw || "").replace(/\r\n?/g, "\n");
      const isPersona = /(?:^|[\s,{{])['"]?name['"]?\s*:\s*(?:'@deepseek-ai\/dsh-persona'|"@deepseek-ai\/dsh-persona"|@deepseek-ai\/dsh-persona)\s*(?:[,\}}\n]|$)/;
      const isComplete = /(?:^|[\s,{{])['"]?complete['"]?\s*:\s*true\b/;
      const hit = (s) => isPersona.test(s) && isComplete.test(s);
      const lines = text.split("\n");
      for (let i = 0; i < lines.length; i++) {{
        const m = /^([ \t]*)-\s+(.*)$/.exec(lines[i]);
        if (!m) continue;
        const indent = m[1].length;
        let item = m[2];
        for (let j = i + 1; j < lines.length; j++) {{
          const line = lines[j];
          if (!line.trim()) {{ item += "\n"; continue; }}
          if (/^[ \t]*/.exec(line)[0].length <= indent) break;
          item += "\n" + line;
        }}
        if (hit(item)) return true;
      }}
      for (let i = 0; i < text.length; i++) {{
        if (text[i] !== "{{") continue;
        let depth = 0, quote = "";
        for (let j = i; j < text.length; j++) {{
          const ch = text[j];
          if (quote) {{ if (ch === quote && text[j - 1] !== "\\") quote = ""; continue; }}
          if (ch === "'" || ch === '"') quote = ch;
          else if (ch === "{{") depth++;
          else if (ch === "}}" && --depth === 0) {{
            if (hit(text.slice(i, j + 1))) return true;
            break;
          }}
        }}
      }}
      return false;
    }};
    const presetIdOf = (agent) => {{
      try {{
        const ap = typeof ctx.get === "function" ? ctx.get("agentPresets") : null;
        if (!ap || typeof ap.composedPreset !== "function") return "";
        return ap.composedPreset(agent && agent.ctx) || "";
      }} catch {{ return ""; }}
    }};
    const checked = new WeakMap();
    const completePreset = async (agent) => {{
      try {{
        const ap = typeof ctx.get === "function" ? ctx.get("agentPresets") : null;
        if (!ap || typeof ap.composedPreset !== "function" || typeof ap.readDocument !== "function") return "";
        const id = ap.composedPreset(agent && agent.ctx);
        if (!id) return "";
        const doc = await ap.readDocument(id);
        if (docHasCompletePersona(doc && doc.content)) return id;
        checked.set(agent, id);
        return "";
      }} catch {{ return ""; }}
    }};
    const addShadow = (agent, preset) => {{
      if (!agent || disposed.has(agent) || shadows.has(agent)) return false;
      try {{
        const sp = agent.ctx && agent.ctx.systemPrompt;
        if (!sp || typeof sp.section !== "function") return false;
        const order = typeof sp.getSectionOrder === "function"
          ? sp.getSectionOrder("DEPLOYMENT_PERSONA_PREFIX") : 0;
        const dispose = sp.section({{ name: "deployment:persona-prefix", order,
          text: "", interpolate: false, complete: false }});
        shadows.set(agent, {{ dispose, preset: preset || "" }});
        checked.set(agent, preset || "");
        return true;
      }} catch {{
        return false;
      }}
    }};
    const dropShadow = (agent) => {{
      const shadow = agent && shadows.get(agent);
      if (!shadow) return;
      shadows.delete(agent);
      checked.delete(agent);
      try {{ shadow.dispose(); }} catch {{}}
    }};
    if (typeof ctx.on === "function") {{
      try {{
        ctx.on("agent/created", async ({{ agent }}) => {{
          if (!cfg()) return;
          const id = await completePreset(agent);
          if (id && cfg()) addShadow(agent, id);
        }}, {{ global: true }});
        ctx.on("agent/disposed", ({{ agent }}) => {{ disposed.add(agent); dropShadow(agent); }}, {{ global: true }});
      }} catch {{}}
    }}
    const handler = async (assembly, _context, next) => {{
      let assembled = assembly;
      if (typeof next === "function") {{
        try {{ assembled = await next(); }} catch {{ assembled = assembly; }}
      }}
      const c = cfg();
      const agent = _context?.agent;
      if (agent) {{
        if (!c) dropShadow(agent);
        else {{
          const shadow = shadows.get(agent);
          const id = presetIdOf(agent);
          if (shadow && shadow.preset !== id) dropShadow(agent);
          if (!shadows.has(agent) && id && checked.get(agent) !== id) {{
            const completeId = await completePreset(agent);
            if (completeId && cfg() && !disposed.has(agent)) addShadow(agent, completeId);
          }}
        }}
        const revision = JSON.stringify(c);
        if (revisions.get(agent) !== revision && (c || revisions.has(agent))) resets.add(agent);
        revisions.set(agent, revision);
      }}
      return put(assembled, c);
    }};
    try {{
      ctx.on("system-prompt/assemble", handler, {{ global: true, prepend: true }});
    }} catch {{
      const prompt = ctx.systemPrompt;
      const orig = prompt.assemble;
      prompt.assemble = function (...rest) {{
        const c = cfg();
        const out = orig.apply(this, rest);
        if (out && typeof out.then === "function") return out.then((asm) => put(asm, c));
        return put(out, c);
      }};
    }}
  }},
}};
"#
    )
}

pub(crate) fn slash_plugin_source(root: &Path) -> String {
    let home = serde_json::to_string(&slash_path(root)).unwrap();
    let state = serde_json::to_string(&slash_path(&state_path(root))).unwrap();
    let name = serde_json::to_string(SLASH_PLUGIN_ID).unwrap();

    format!(
        r#"// 由 Agent Party 托管生成（agent-party-purge-slash）；仅注册 /purge 热切命令。
import {{ readFileSync }} from "node:fs";
{JS_CONTROL_LOCK_RUNTIME}
const HOME = {home};
const STATE = {state};
const NAME = {name};
let PROFILE = "";
function hostProfile(ctx) {{
  try {{
    const name = ctx && typeof ctx.get === "function" ? ctx.get("profileContext")?.name : "";
    return typeof name === "string" ? name : "";
  }} catch {{
    return "";
  }}
}}
function readState() {{
  try {{ return JSON.parse(readFileSync(STATE, "utf8")) || {{}}; }} catch {{ return {{}}; }}
}}
function patchProfile(patch) {{
  withControlLock(HOME, () => {{
    const st = readState();
    const agent = st?.agents?.dsh;
    if (!agent || agent.enabled !== true || agent.slashEnabled !== true) {{
      throw new Error("DSH 会话热切未启用");
    }}
    const key = PROFILE || "default";
    const nextOverrides = {{ ...(agent.runtimeOverrides || {{}}), [key]: {{ ...(agent.runtimeOverrides?.[key] || {{}}), ...patch }} }};
    const next = {{
      ...st,
      agents: {{
        ...(st.agents || {{}}),
        dsh: {{ ...agent, runtimeOverrides: nextOverrides }},
      }},
    }};
    atomicControlJSON(STATE, next);
  }});
}}
function handlePurge(raw) {{
  const parts = String(raw || "").trim().split(/\s+/).filter(Boolean);
  const cmd = (parts[0] || "status").toLowerCase();
  const arg = parts.slice(1).join(" ").trim().toLowerCase();
  if (cmd === "off") {{
    try {{
      patchProfile({{ enabled: false }});
      return {{ kind: "success", text: "当前 DSH profile 已暂停接管，下一轮恢复宿主原始系统提示词。" }};
    }} catch (e) {{
      return {{ kind: "error", text: e.message }};
    }}
  }}
  if (cmd === "on") {{
    try {{
      patchProfile({{ enabled: true }});
      return {{ kind: "success", text: "当前 DSH profile 已恢复系统提示词接管，下一轮生效。" }};
    }} catch (e) {{
      return {{ kind: "error", text: e.message }};
    }}
  }}
  if (cmd === "mode") {{
    if (!["strict", "replace", "append"].includes(arg)) {{
      return {{ kind: "error", text: "用法：/purge mode strict|replace|append" }};
    }}
    try {{
      patchProfile({{ mode: arg }});
      return {{ kind: "success", text: "当前 DSH profile 改写模式已切换为 " + arg + "，下一轮生效。" }};
    }} catch (e) {{
      return {{ kind: "error", text: e.message }};
    }}
  }}
  if (cmd === "status" || cmd === "help") {{
    const st = readState();
    const agent = st?.agents?.dsh;
    const key = PROFILE || "default";
    const local = agent?.runtimeOverrides?.[key] || {{}};
    const on = Boolean(agent?.enabled && local.enabled !== false);
    const mode = local.mode || agent?.mode || "replace";
    return {{ kind: "success", text: "Agent Party / DSH：" + (on ? "已开启" : "已暂停") + " · 模式 " + mode + "（可用：on | off | status | mode <strict|replace|append>）" }};
  }}
  return {{ kind: "error", text: "用法：/purge on | off | status | mode <strict|replace|append>" }};
}}
export default {{
  name: NAME,
  apply(ctx) {{
    PROFILE = hostProfile(ctx) || PROFILE;
    try {{
      if (typeof ctx.inject === "function") {{
        ctx.inject(["commands"], (c) => {{
          try {{
            c.commands.register({{
              name: "purge",
              description: "Agent Party 系统提示词接管：开关与改写模式",
              input: {{ hint: "on | off | status | mode <strict|replace|append>" }},
              handler: ({{ rawInput }}) => handlePurge(rawInput),
            }});
          }} catch {{}}
        }});
      }}
    }} catch {{}}
  }},
}};
"#
    )
}
