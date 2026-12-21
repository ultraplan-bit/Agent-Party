//! 供 DSH / Pi / OMP / OpenCode 运行时插件共享的 JS 核心片段：
//! - 身份行清洗与 Pi 文档清洗
//! - replace / strict / append / off 改写语义
//! - 有界 Provenance 来源追踪（热切回 off 或换模式时精确还原宿主原始段）
//! - 带 PID 回收的同步文件锁与原子 JSON 写入（供 /purge 写 state.json）

pub(crate) const JS_REWRITE_RUNTIME: &str = r#"
function stripPiDocs(text) {
  let out = String(text ?? "");
  const joinCut = (start, end) => {
    const before = out.slice(0, start).replace(/[\r\n]+$/, "");
    const after = out.slice(end).replace(/^[\r\n]+/, "");
    return before && after ? `${before}\n\n${after}` : (before || after);
  };
  const docsPrefix = "Pi documentation (read only when the user asks about ";
  const tagAt = (() => {
    const lf = out.indexOf("<docs>\n" + docsPrefix);
    return lf !== -1 ? lf : out.indexOf("<docs>\r\n" + docsPrefix);
  })();
  if (tagAt !== -1) {
    const tagEnd = out.indexOf("</docs>", tagAt + 6);
    if (tagEnd !== -1) {
      let end = tagEnd + 7;
      if (out[end] === "\r") end += 1;
      if (out[end] === "\n") end += 1;
      out = joinCut(tagAt, end);
    }
  }
  const bareAt = out.indexOf(docsPrefix);
  if (bareAt !== -1) {
    for (const endMarker of ["following related cross-references.", "(e.g., tui.md for TUI API details)"]) {
      const endAt = out.indexOf(endMarker, bareAt + docsPrefix.length);
      if (endAt !== -1) {
        const nl = out.indexOf("\n", endAt + endMarker.length);
        out = joinCut(bareAt, nl === -1 ? out.length : nl + 1);
        break;
      }
    }
  }
  return out;
}

function stripIdentity(text) {
  const self = /^\s*(?:You are|You're|你是|您是|我(?:是|现在扮演|就是))/i;
  const named = /(Claude|ChatGPT|GPT-?[45]|Gemini|Codex|Copilot|DeepSeek|Qwen|Kimi|GLM|Cursor|Windsurf|OpenCode|ZCode|CodeBuddy|Hermes|Grok|Antigravity|AI (?:assistant|model)|coding (?:assistant|agent)|语言模型|助手)/i;
  return stripPiDocs(text).split(/\r?\n/).filter(line => !(self.test(line) && named.test(line))).join("\n").trim();
}

function cleanManaged(text) {
  return String(text ?? "")
    .replace(/^# >>> agent-party-prompt[^\S\r\n]*\r?\n[\s\S]*?^# <<< agent-party-prompt[^\S\r\n]*(?:\r?\n|$)/gm, "")
    .trim();
}

function rewriteTexts(hostTexts, persona, mode) {
  if (mode === "off" || !persona) return hostTexts;
  const host = (Array.isArray(hostTexts) ? hostTexts : []).map(t => String(t ?? "")).filter(t => t.trim());
  if (mode === "strict") return [persona];
  if (mode === "append") return [...host, persona];
  return [persona, ...host.map(stripIdentity).filter(Boolean)];
}

function rewriteSections(sections, persona, mode, name = "agent-party-purge", options = {}) {
  const list = Array.isArray(sections) ? sections : [];
  if (mode === "off" || !persona) return list;
  const extra = {};
  if (options.order !== undefined) extra.order = options.order;
  if (options.complete !== undefined) extra.complete = options.complete;
  if (mode === "strict") return [{ name, text: persona, interpolate: false, ...extra }];
  if (mode === "append") return [...list, { name, text: persona, interpolate: false, ...extra }];
  const kept = list.map(s => typeof s?.text === "string" ? { ...s, text: stripIdentity(s.text) } : s)
    .filter(s => typeof s?.text !== "string" || s.text.trim());
  return [{ name, text: persona, interpolate: false, ...extra }, ...kept];
}

function createProvenance(limit = 64) {
  const values = new Map();
  const objects = new WeakMap();
  const key = value => JSON.stringify(value);
  function remember(before, after, aliases = []) {
    const beforeKey = key(before), afterKey = key(after);
    if (beforeKey === afterKey) return after;
    const entry = { before: structuredClone(before), beforeKey, afterKey };
    if (after && typeof after === "object") objects.set(after, entry);
    for (const candidate of [after, ...aliases]) {
      const id = key(candidate), previous = values.get(id);
      values.set(id, previous && previous.beforeKey !== beforeKey ? { ambiguous: true } : previous?.ambiguous ? previous : entry);
    }
    while (values.size > limit) values.delete(values.keys().next().value);
    return after;
  }
  function restore(value) {
    const id = key(value);
    const direct = value && typeof value === "object" ? objects.get(value) : null;
    const entry = direct?.afterKey === id ? direct : values.get(id);
    return entry && !entry.ambiguous ? structuredClone(entry.before) : value;
  }
  return { remember, restore };
}

function createTextRewriter() {
  const provenance = createProvenance();
  return (texts, persona, mode) => {
    const host = provenance.restore(texts);
    if (mode === "off" || !persona) return host;
    const next = rewriteTexts(host, persona, mode);
    return provenance.remember(host, next, [[next.join("\n\n")]]);
  };
}

function createSectionRewriter() {
  const provenance = createProvenance();
  return (sections, persona, mode, name = "agent-party-purge", options = {}) => {
    const host = provenance.restore(sections);
    if (mode === "off" || !persona) return host;
    return provenance.remember(host, rewriteSections(host, persona, mode, name, options));
  };
}

function createContentRewriter() {
  const provenance = createProvenance();
  return (blocks, persona, mode) => {
    const host = provenance.restore(blocks);
    if (mode === "off" || !persona || !Array.isArray(host)) return host;
    let next;
    if (mode === "strict") {
      const text = host.find(b => b?.type === "text");
      const own = { ...text, type: "text", text: persona };
      next = [own, ...host.filter(b => b?.type !== "text")];
    } else {
      const kept = mode === "replace" ? host.map(b => typeof b?.text === "string" ? { ...b, text: stripIdentity(b.text) } : b) : host;
      const own = { type: "text", text: persona };
      next = mode === "append" ? [...kept, own] : [own, ...kept];
    }
    return provenance.remember(host, next);
  };
}

const apRewrite = createTextRewriter();
const apRewriteSections = createSectionRewriter();
const apRewriteContent = createContentRewriter();
"#;

pub(crate) const JS_CONTROL_LOCK_RUNTIME: &str = r#"
import * as controlFs from "node:fs";
import { resolve as resolveControlRoot } from "node:path";
import { randomUUID as controlUUID } from "node:crypto";
const controlHeld = new Set();

function withControlLock(root, work) {
  const key = resolveControlRoot(root);
  if (controlHeld.has(key)) return work();
  controlFs.mkdirSync(key, { recursive: true });
  const file = key + "/.apply.lock";
  const deadline = Date.now() + 3000;
  let delay = 5;
  let fd;
  for (;;) {
    try { fd = controlFs.openSync(file, "wx", 0o600); break; }
    catch (error) {
      if (error.code !== "EEXIST") throw error;
      let bytes = null, owner = null;
      try { bytes = controlFs.readFileSync(file, "utf8"); owner = JSON.parse(bytes); } catch {}
      const pidValid = Number.isSafeInteger(owner?.pid) && owner.pid > 0;
      let dead = false;
      if (pidValid) {
        try { process.kill(owner.pid, 0); } catch (e) { dead = e.code === "ESRCH"; }
      }
      let stable = false;
      try { stable = controlFs.readFileSync(file, "utf8") === bytes; } catch {}
      const expired = Date.now() >= deadline;
      if (stable && (dead || (!pidValid && expired))) {
        try { controlFs.unlinkSync(file); continue; } catch {}
      }
      if (expired) throw new Error(`另一个配置操作尚未结束（PID ${owner?.pid ?? "unknown"}）：${file}`);
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, delay);
      delay = Math.min(delay * 2, 50);
    }
  }
  const token = controlUUID();
  try {
    controlFs.writeFileSync(fd, JSON.stringify({ pid: process.pid, token, at: new Date().toISOString() }));
    controlFs.fsyncSync(fd);
    controlFs.closeSync(fd);
    fd = undefined;
    controlHeld.add(key);
    return work();
  } finally {
    controlHeld.delete(key);
    if (fd !== undefined) controlFs.closeSync(fd);
    try { if (JSON.parse(controlFs.readFileSync(file, "utf8")).token === token) controlFs.unlinkSync(file); } catch {}
  }
}

function atomicControlJSON(file, value) {
  const tmp = file + ".tmp-" + controlUUID();
  try {
    controlFs.writeFileSync(tmp, JSON.stringify(value, null, 2) + "\n", { flag: "wx", mode: 0o600 });
    controlFs.renameSync(tmp, file);
  } finally { controlFs.rmSync(tmp, { force: true }); }
}
"#;
