//! Pi 与 Oh My Pi (OMP) 原生扩展接管通道：
//! - 落点：`~/.pi/agent/extensions/agent-party-purge.ts` / `~/.omp/agent/extensions/agent-party-purge.ts`
//! - Pi 1.8+ 优先通过 `context_with_system` 精准改写结构化 `msg.sections`，保留其他扩展注入的 section
//! - 旧版 Pi 与 OMP 通过 `before_agent_start` 改写 `systemPrompt`
//! - 按 `slash_enabled` 注册 `/purge [on|off|status|reload|mode strict|replace|append]`

use super::js_runtime::JS_REWRITE_RUNTIME;
use super::stash::{looks_owned, remove_owned_file, write_owned_file};
use super::state::{
    active_prompt_path, slash_path, state_path, AgentPromptTakeoverConfig,
};
use crate::app_config::AppType;
use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

const EXTENSION_FILENAME: &str = "agent-party-purge.ts";

pub(crate) fn extension_file(app: &AppType) -> Result<PathBuf, AppError> {
    let agent_dir = match app {
        AppType::Pi => crate::pi_config::get_pi_agent_dir()?,
        AppType::Omp => crate::omp_config::get_omp_agent_dir()?,
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Unsupported Pi/OMP extension app: {}",
                app.as_str()
            )))
        }
    };
    Ok(agent_dir.join("extensions").join(EXTENSION_FILENAME))
}

pub(crate) fn is_installed(app: &AppType) -> bool {
    let Ok(file) = extension_file(app) else {
        return false;
    };
    fs::read_to_string(&file)
        .ok()
        .is_some_and(|text| looks_owned(&text))
}

pub(crate) fn sync(
    root: &Path,
    app: &AppType,
    config: &AgentPromptTakeoverConfig,
) -> Result<(), AppError> {
    let file = extension_file(app)?;
    if config.enabled {
        let source = extension_source(root, app, config.slash_enabled);
        write_owned_file(root, &file, &source)?;
    } else {
        let _ = remove_owned_file(root, &file)?;
    }
    Ok(())
}

pub(crate) fn extension_source(root: &Path, app: &AppType, register_slash: bool) -> String {
    let state = serde_json::to_string(&slash_path(&state_path(root))).unwrap();
    let active = serde_json::to_string(&slash_path(&active_prompt_path(root, app))).unwrap();
    let harness = serde_json::to_string(app.as_str()).unwrap();
    let slash_flag = if register_slash { "true" } else { "false" };

    format!(
        r##"// agent-party-purge 托管扩展：每轮热读 state.json 与 active/{app_key}.md。
import {{ readFileSync }} from "node:fs";
const STATE = {state};
const ACTIVE = {active};
const HARNESS = {harness};
const REGISTER_SLASH = {slash_flag};
{JS_REWRITE_RUNTIME}

function readState() {{
  try {{
    const st = JSON.parse(readFileSync(STATE, "utf8"));
    return st && typeof st === "object" && !Array.isArray(st) ? st : null;
  }} catch {{ return null; }}
}}

function readActiveBody() {{
  try {{
    return readFileSync(ACTIVE, "utf8").trim();
  }} catch {{ return ""; }}
}}

export default function agentPartyPurge(api) {{
  let forced = null, explicitMode = null, commandEpoch = null;
  let rewrite = createTextRewriter();
  let messageRecords = new Map(), sectionRecords = new Map(), generated = createProvenance(), bridge = null, lastCwd = "";
  let structuredSystemHost = false;

  function cwdOf(event) {{
    return String(event?.systemPromptOptions?.cwd ?? process.cwd()).replace(/\\/g, "/");
  }}
  function interpolatePersona(text, cwd) {{
    if (!text || !text.includes("{{{{cwd}}}}")) return text;
    return cwd ? text.split("{{{{cwd}}}}").join(cwd) : text.replace(/[ \t]*\{{\{{cwd\}}\}}[ \t]*/g, " ").replace(/[ \t]+\n/g, "\n");
  }}
  function hasStructuredSections(event) {{
    const sections = event?.systemPromptOptions?.sections;
    return HARNESS === "pi" && !!sections && typeof sections === "object" && !Array.isArray(sections);
  }}
  function isSectionedSystemMessage(msg) {{
    return !!msg?.sections && typeof msg.sections === "object" && !Array.isArray(msg.sections);
  }}
  function config() {{
    const st = readState();
    const agent = st?.agents?.[HARNESS];
    const epoch = String(st?.epoch ?? 0);
    if (commandEpoch !== null && commandEpoch !== epoch) {{
      forced = null; explicitMode = null; commandEpoch = null;
    }}
    const baseEnabled = Boolean(agent && agent.enabled === true);
    const onFlag = forced !== null ? (baseEnabled && forced) : baseEnabled;
    const mode = explicitMode || agent?.mode || "replace";
    const body = readActiveBody();
    const validMode = ["strict", "replace", "append"].includes(mode);
    return {{ on: onFlag && validMode && Boolean(body), mode: validMode ? mode : "replace", body, epoch, baseEnabled }};
  }}
  function recordFor(map, msg, index) {{
    const key = msg.role + ":" + (msg.id ?? msg.timestamp ?? index);
    if (!map.has(key)) map.set(key, createProvenance());
    while (map.size > 64) map.delete(map.keys().next().value);
    return map.get(key);
  }}
  function cleanProjectContext(text) {{
    if (typeof text !== "string" || !text.includes("# >>> agent-party-prompt")) return text;
    const cleaned = cleanManaged(text);
    const stripped = cleaned.replace(/<project_instructions[^>]*>\s*<\/project_instructions>/g, "").replace(/\n{{3,}}/g, "\n\n").trim();
    const inner = stripped.replace(/^<project_context>\s*/, "").replace(/\s*<\/project_context>$/, "").trim();
    if (!inner || inner === "Project-specific instructions and guidelines:") return "";
    return stripped;
  }}
  function isPiDefaultDocs(text) {{
    if (typeof text !== "string") return false;
    return stripPiDocs(text).trim() === "";
  }}
  function rewritePiSections(sections, persona, mode) {{
    const out = {{}};
    if (mode === "strict") {{
      out.preamble = persona;
      return out;
    }}
    if (mode === "replace") {{
      const keptPreamble = typeof sections.preamble === "string" ? stripIdentity(sections.preamble) : "";
      out.preamble = keptPreamble ? persona + "\n\n" + keptPreamble : persona;
      for (const [name, value] of Object.entries(sections)) {{
        if (name === "preamble") continue;
        if (value === null) {{ out[name] = null; continue; }}
        if (typeof value !== "string") {{ out[name] = value; continue; }}
        if (name === "docs" && isPiDefaultDocs(value)) continue;
        const nextVal = name === "project_context" ? cleanProjectContext(value)
          : (name === "docs" ? stripPiDocs(value) : value);
        if (nextVal) out[name] = nextVal;
      }}
      return out;
    }}
    if (mode === "append") {{
      for (const [name, value] of Object.entries(sections)) {{
        if (value === null) {{ out[name] = null; continue; }}
        if (typeof value !== "string") {{ out[name] = value; continue; }}
        const nextVal = name === "project_context" ? cleanProjectContext(value) : value;
        if (nextVal) out[name] = nextVal;
      }}
      out["agent-party-purge"] = persona;
      return out;
    }}
    for (const [name, value] of Object.entries(sections)) {{
      if (value === null) {{ out[name] = null; continue; }}
      if (typeof value === "string" && name === "project_context" && value.includes("# >>> agent-party-prompt")) {{
        const cleaned = cleanProjectContext(value);
        if (cleaned) out[name] = cleaned;
        continue;
      }}
      out[name] = value;
    }}
    return out;
  }}
  function rewritePiDeltaSections(sections, mode) {{
    if (mode === "strict") return {{}};
    const patched = {{}};
    for (const [name, value] of Object.entries(sections)) {{
      if (name === "docs" && mode === "replace" && isPiDefaultDocs(value)) continue;
      if (name === "project_context" && typeof value === "string" && value.includes("# >>> agent-party-prompt")) {{
        const cleaned = cleanProjectContext(value);
        patched[name] = cleaned || null;
        continue;
      }}
      patched[name] = value;
    }}
    return patched;
  }}

  api.on("session_start", async () => {{
    forced = null; explicitMode = null; commandEpoch = null;
    rewrite = createTextRewriter(); messageRecords = new Map(); sectionRecords = new Map();
    generated = createProvenance(); bridge = null; structuredSystemHost = false;
  }});

  api.on("before_agent_start", async event => {{
    const c = config();
    const cwd = cwdOf(event);
    lastCwd = cwd;
    if (hasStructuredSections(event)) {{
      structuredSystemHost = true;
      bridge = null;
      return;
    }}
    const persona = c.on ? interpolatePersona(c.body, cwd) : "";
    const input = Array.isArray(event.systemPrompt) ? event.systemPrompt : [event.systemPrompt ?? ""];
    const restored = rewrite(input, "", "off");
    let next = rewrite(input, persona, c.on ? c.mode : "off");
    if (!c.on) {{
      const list = Array.isArray(next) ? next : [next];
      next = list.map(t => typeof t === "string" && t.includes("# >>> agent-party-prompt") ? cleanManaged(t) : t);
    }}
    const finalPrompt = HARNESS === "omp" ? next : (Array.isArray(next) ? next : [next]).join("\n\n");
    if (c.on) bridge = {{ before: restored.join("\n\n"), after: (Array.isArray(next) ? next : [next]).join("\n\n") }};
    if (!c.on && event?.systemPromptOptions && finalPrompt === event.systemPrompt) return;
    return {{ systemPrompt: finalPrompt }};
  }});

  if (HARNESS === "pi") {{
    try {{
      api.on("context_with_system", async event => {{
        if (!Array.isArray(event.messages)) return;
        const c = config(), messages = event.messages;
        const persona = c.on ? interpolatePersona(c.body, lastCwd || cwdOf({{}})) : "";
        for (let i = messages.length - 1; i >= 0; i--) {{
          if (generated.restore(messages[i]) === null) messages.splice(i, 1);
        }}
        let seenLeadingSystem = false;
        for (let i = 0; i < messages.length; i++) {{
          const msg = messages[i];
          if (msg.role !== "system") continue;
          const roleIndex = messages.slice(0, i).filter(m => m.role === msg.role).length;
          if (isSectionedSystemMessage(msg) || structuredSystemHost) {{
            const isLeading = !seenLeadingSystem;
            seenLeadingSystem = true;
            if (isSectionedSystemMessage(msg)) {{
              const secProv = recordFor(sectionRecords, msg, roleIndex);
              const hostSections = secProv.restore(msg.sections);
              const nextSections = isLeading
                ? rewritePiSections(hostSections, persona, c.on ? c.mode : "off")
                : rewritePiDeltaSections(hostSections, c.on ? c.mode : "off");
              msg.sections = secProv.remember(hostSections, nextSections);
            }}
            if (typeof msg.content === "string" && msg.content.length > 0) {{
              const provenance = recordFor(messageRecords, msg, roleIndex);
              const host = provenance.restore(msg.content);
              const next = c.on && c.mode === "strict" ? (isLeading && !isSectionedSystemMessage(msg) ? persona : "")
                : (!c.on && host.includes("# >>> agent-party-prompt") ? cleanManaged(host) : host);
              msg.content = provenance.remember(host, next);
            }} else if (!isSectionedSystemMessage(msg) && isLeading && c.on) {{
              const provenance = recordFor(messageRecords, msg, roleIndex);
              const host = provenance.restore(msg.content);
              const next = typeof host === "string" ? rewriteTexts([host], persona, c.mode).join("\n\n") : createContentRewriter()(host, persona, c.mode);
              msg.content = provenance.remember(host, next);
            }}
            continue;
          }}
          const provenance = recordFor(messageRecords, msg, roleIndex);
          let host = provenance.restore(msg.content);
          if (bridge) {{
            if (host === bridge.after) host = bridge.before;
            else if (Array.isArray(host)) host = host.map(b => b?.text === bridge.after ? {{ ...b, text: bridge.before }} : b);
          }}
          let next = host;
          if (c.on) {{
            next = typeof host === "string" ? rewriteTexts([host], persona, c.mode).join("\n\n") : createContentRewriter()(host, persona, c.mode);
          }} else if (typeof host === "string" && host.includes("# >>> agent-party-prompt")) {{
            next = cleanManaged(host);
          }}
          msg.content = provenance.remember(host, next);
        }}
        if (c.on && !messages.some(m => m.role === "system")) {{
          const own = {{ role: "system", content: persona }};
          generated.remember(null, own); messages.unshift(own);
        }}
      }});
    }} catch {{}}
  }}

  if (REGISTER_SLASH) {{
    api.registerCommand("purge", {{
      description: "Agent Party 系统提示词接管：开关与改写模式",
      getArgumentCompletions: prefix => ["on", "off", "status", "reload", "mode"].filter(v => v.startsWith(prefix)).map(value => ({{ value, label: value }})),
      handler: async (args, ctx) => {{
        const [cmd = "", want] = String(args).trim().split(/\s+/);
        const tell = (text, level = "info") => ctx.ui.notify(text, level);
        const c = config();
        const summary = "状态: " + (c.on ? "开启" : "关闭") + "\n模式: " + c.mode;
        if (cmd === "status") return tell(summary);
        if (cmd === "reload") return tell("已重读最新配置与提示词（每轮自动热读，无需重启）\n" + summary);
        if (cmd === "off" || (!cmd && c.on)) {{ forced = false; commandEpoch = c.epoch; return tell("本会话已暂停接管，下一轮恢复宿主原始系统提示词"); }}
        if (cmd === "on" || !cmd) {{
          if (!c.baseEnabled) return tell("请先在 Agent Party 中启用系统提示词接管", "error");
          if (!c.body) return tell("未找到可用提示词正文", "error");
          forced = true; commandEpoch = c.epoch;
          return tell("本会话已恢复接管，下一轮生效");
        }}
        if (cmd === "mode") {{
          if (!["strict", "replace", "append"].includes(want)) return tell("用法: /purge mode strict|replace|append", "error");
          explicitMode = want; commandEpoch = c.epoch;
          return tell("本会话模式已切换为 " + want + "，下一轮生效");
        }}
        tell("用法: /purge [on|off|status|reload|mode strict|replace|append]", "error");
      }},
    }});
  }}
}}
"##,
        app_key = app.as_str(),
    )
}
