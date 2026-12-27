const KEYLESS_GEMINI_CLI_AUTH_TYPES = new Set([
  "oauth-personal",
  "vertex-ai",
  "cloud-shell",
  "compute-default-credentials",
  "gateway",
]);

function asRecord(value: unknown): Record<string, unknown> | undefined {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;
}

function settingsFromJson(value: string): Record<string, unknown> | undefined {
  try {
    return asRecord(JSON.parse(value.trim() || "{}"));
  } catch {
    return undefined;
  }
}

function nonEmptyEnvValue(envText: string, key: string): boolean {
  let found = false;
  for (const line of envText.split(/\r?\n/)) {
    const trimmed = line.trim().replace(/^export\s+/, "");
    const equal = trimmed.indexOf("=");
    if (equal <= 0 || trimmed.slice(0, equal).trim() !== key) continue;
    const value = trimmed
      .slice(equal + 1)
      .trim()
      .replace(/^(['"])(.*)\1$/, "$2");
    found = Boolean(value);
  }
  return found;
}

/** True when native Gemini CLI auth or a credential reference supplies a key. */
export function hasGeminiCliCredentialReference(
  envText: string,
  configText: string,
): boolean {
  const config = settingsFromJson(configText);
  const selectedType = asRecord(asRecord(config?.security)?.auth)?.selectedType;
  if (
    typeof selectedType === "string" &&
    KEYLESS_GEMINI_CLI_AUTH_TYPES.has(selectedType)
  ) {
    return true;
  }
  return [
    "GOOGLE_API_KEY",
    "GOOGLE_GENAI_USE_VERTEXAI",
    "GOOGLE_APPLICATION_CREDENTIALS",
  ].some((key) => nonEmptyEnvValue(envText, key));
}
