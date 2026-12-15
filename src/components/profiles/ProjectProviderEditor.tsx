import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input, fieldClass } from "@/components/ui/input";
import ApiKeyInput from "@/components/providers/forms/ApiKeyInput";
import { InlineEndpoints } from "@/components/providers/forms/InlineEndpoints";
import { generateUUID } from "@/utils/uuid";
import type { Provider } from "@/types";

function validAddress(raw: string) {
  try {
    const url = new URL(raw);
    return (
      ["http:", "https:"].includes(url.protocol) &&
      !url.username &&
      !url.password &&
      !url.search &&
      !url.hash
    );
  } catch {
    return false;
  }
}

/** The form only edits the local draft. The project save owns persistence. */
export default function ProjectProviderEditor({
  provider,
  onCancel,
  onUse,
}: {
  provider: Provider | null;
  onCancel: () => void;
  onUse: (draft: Provider) => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const env = provider?.settingsConfig.env ?? {};
  const endpoints = provider?.meta?.custom_endpoints ?? {};
  const [name, setName] = useState(provider?.name ?? "");
  const [url, setUrl] = useState<string>(env.ANTHROPIC_BASE_URL ?? "");
  const [auth, setAuth] = useState(
    env.ANTHROPIC_AUTH_TOKEN ? "ANTHROPIC_AUTH_TOKEN" : "ANTHROPIC_API_KEY",
  );
  const [key, setKey] = useState<string>(env[auth] ?? "");
  const [urls, setUrls] = useState(() => Object.keys(endpoints));
  const [autoSelect, setAutoSelect] = useState(
    provider?.meta?.endpointAutoSelect ?? true,
  );
  const [submitted, setSubmitted] = useState(false);
  const invalid =
    !name.trim() ||
    !validAddress(url) ||
    !key.trim() ||
    !urls.every(validAddress);
  return (
    <form
      data-unsaved-ignore
      noValidate
      aria-labelledby={id}
      className="space-y-3 rounded-control border border-border bg-subtle p-4"
      onSubmit={(event) => {
        event.preventDefault();
        setSubmitted(true);
        if (invalid) return;
        const nextEnv = { ...env, ANTHROPIC_BASE_URL: url.trim() };
        delete nextEnv.ANTHROPIC_AUTH_TOKEN;
        delete nextEnv.ANTHROPIC_API_KEY;
        nextEnv[auth] = key.trim();
        onUse({
          id: provider?.id ?? generateUUID(),
          name: name.trim(),
          settingsConfig: { ...provider?.settingsConfig, env: nextEnv },
          meta: {
            apiFormat: provider?.meta?.apiFormat,
            isFullUrl: provider?.meta?.isFullUrl,
            authBinding: provider?.meta?.authBinding,
            providerType: provider?.meta?.providerType,
            endpointAutoSelect: autoSelect,
            custom_endpoints: Object.fromEntries(
              urls.map((address) => [
                address,
                endpoints[address] ?? { url: address, addedAt: Date.now() },
              ]),
            ),
          },
        });
      }}
    >
      <h3 id={id} className="text-sm font-semibold text-fg-1">
        {t(
          provider
            ? "provider.editProvider"
            : "profiles.editor.newProjectProvider",
        )}
      </h3>
      <div className="grid items-end gap-3 sm:grid-cols-2">
        <label className="space-y-2 text-caption font-medium">
          <span>{t("providerForm.supplierName")}</span>
          <Input
            value={name}
            autoFocus={!provider}
            onChange={(e) => setName(e.target.value)}
            aria-required
          />
        </label>
        <label className="space-y-2 text-caption font-medium">
          <span>{t("profiles.editor.projectAuth")}</span>
          <select
            className={fieldClass + " h-control"}
            value={auth}
            onChange={(e) => setAuth(e.target.value)}
          >
            <option value="ANTHROPIC_API_KEY">API Key</option>
            <option value="ANTHROPIC_AUTH_TOKEN">Auth Token</option>
          </select>
        </label>
        <label className="space-y-2 text-caption font-medium">
          <span>{t("providerForm.apiEndpoint")}</span>
          <Input
            type="url"
            value={url}
            autoFocus={!!provider}
            placeholder="https://api.anthropic.com"
            onChange={(e) => setUrl(e.target.value)}
            aria-required
          />
        </label>
        <ApiKeyInput
          value={key}
          onChange={setKey}
          required
          label={auth === "ANTHROPIC_API_KEY" ? "API Key" : "Auth Token"}
        />
      </div>
      <InlineEndpoints
        project
        url={url}
        urls={urls}
        autoSelect={autoSelect}
        onUrlChange={setUrl}
        onUrlsChange={setUrls}
        onAutoSelectChange={setAutoSelect}
      />
      {submitted && invalid && (
        <p role="alert" className="text-xs text-danger-text">
          {t("profiles.editor.projectProviderInvalid")}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <p className="me-auto flex-1 basis-72 text-xs leading-relaxed text-fg-2">
          {t("profiles.editor.projectProviderHint")}
        </p>
        <Button type="button" variant="outline" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button type="submit">{t("profiles.editor.useProjectProvider")}</Button>
      </div>
    </form>
  );
}
