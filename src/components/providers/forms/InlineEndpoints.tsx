import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Plus, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { AppId } from "@/lib/api";
import { vscodeApi, type EndpointLatencyResult } from "@/lib/api/vscode";
import { ENDPOINT_TIMEOUT_SECS, parseEndpointUrl } from "./EndpointSpeedTest";

interface InlineEndpointsProps {
  appId?: AppId;
  url: string;
  onUrlChange: (url: string) => void;
  urls: string[];
  onUrlsChange: (urls: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (autoSelect: boolean) => void;
  project: boolean;
}

export function countBackupEndpoints(url: string, urls: string[]): number {
  const active = parseEndpointUrl(url).url || url.trim();
  const entries = Array.from(
    new Set(
      [...urls, url]
        .map((value) => parseEndpointUrl(value).url || value.trim())
        .filter(Boolean),
    ),
  );
  return entries.filter((entry) => entry !== active).length;
}

// The parent owns the draft, including a project's copy. Testing never persists endpoints.
export function InlineEndpoints({
  appId = "claude",
  url,
  onUrlChange,
  urls,
  onUrlsChange,
  autoSelect,
  onAutoSelectChange,
  project,
}: InlineEndpointsProps) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const [candidate, setCandidate] = useState("");
  const [addError, setAddError] = useState("");
  const [testError, setTestError] = useState("");
  const [pending, setPending] = useState(false);
  const [results, setResults] = useState(
    new Map<string, EndpointLatencyResult>(),
  );
  const request = useRef(0);
  const active = parseEndpointUrl(url).url;
  const activeEntry = active || url.trim();
  const entries = Array.from(
    new Set(
      [...urls, url]
        .map((value) => parseEndpointUrl(value).url || value.trim())
        .filter(Boolean),
    ),
  );
  const backupCount = entries.filter((entry) => entry !== activeEntry).length;
  const canTestSpeed = entries.length > 1;
  const endpointsKey = JSON.stringify(entries);
  // Ignore late results after changing a draft, switching scope or closing the editor.
  useEffect(() => {
    setPending(false);
    setTestError("");
    if (entries.length < 2) {
      setResults(new Map());
    }
    return () => {
      request.current++;
    };
  }, [url, endpointsKey, autoSelect, project, appId, entries.length]);

  const select = (next: string) => {
    if (next === active) return;
    if (
      active &&
      !urls.some((value) => parseEndpointUrl(value).url === active)
    ) {
      onUrlsChange([...urls, active]);
    }
    onUrlChange(next);
  };

  const add = () => {
    const checked = parseEndpointUrl(candidate);
    if (checked.error) return setAddError(t(checked.error));
    if (entries.includes(checked.url))
      return setAddError(t("endpointTest.urlExists"));
    onUrlsChange([...urls, checked.url]);
    if (!url.trim()) onUrlChange(checked.url);
    setCandidate("");
    setAddError("");
  };

  const remove = (entry: string) => {
    const remaining = urls.filter(
      (value) => (parseEndpointUrl(value).url || value.trim()) !== entry,
    );
    onUrlsChange(remaining);
    if (entry === (active || url.trim())) onUrlChange(remaining[0] ?? "");
    setAddError("");
  };

  const testAll = async () => {
    if (entries.length < 2) return;
    const invalid = entries.map(parseEndpointUrl).find((item) => item.error);
    if (invalid?.error) return setTestError(t(invalid.error));
    const token = ++request.current;
    const targetsToTest = [...entries];
    setTestError("");
    setPending(true);
    setResults(new Map());
    try {
      const response = await vscodeApi.testApiEndpoints(targetsToTest, {
        timeoutSecs: ENDPOINT_TIMEOUT_SECS[appId],
      });
      if (token !== request.current) return;
      const measured = new Map(response.map((item) => [item.url, item]));
      setResults(
        new Map(
          targetsToTest.map((endpoint) => [
            endpoint,
            measured.get(endpoint) ?? { url: endpoint, latency: null },
          ]),
        ),
      );
      if (autoSelect) {
        const best = response
          .filter(
            (item) =>
              targetsToTest.includes(item.url) &&
              !item.error &&
              typeof item.latency === "number",
          )
          .sort((a, b) => a.latency! - b.latency!)[0];
        if (best) select(best.url);
      }
    } catch {
      if (token === request.current) setTestError(t("endpointTest.failed"));
    } finally {
      if (token === request.current) setPending(false);
    }
  };

  const resultLabel = (entry: string) => {
    const result = results.get(entry);
    if (!result) return null;
    return (
      <span className="shrink-0 text-xs tabular-nums text-fg-2">
        {typeof result.latency === "number" && !result.error
          ? Math.round(result.latency) + " ms"
          : t("endpointTest.failed")}
        {result.status ? " · HTTP " + result.status : null}
      </span>
    );
  };

  return (
    <div className="space-y-2 border-t border-border pt-2">
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="compact"
          variant="ghost"
          className="me-auto px-1"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          <ChevronDown
            aria-hidden="true"
            className={expanded ? "h-4 w-4" : "h-4 w-4 -rotate-90"}
          />
          {t("profiles.editor.backupEndpoints")}
          {backupCount > 0 ? ` (${backupCount})` : ""}
        </Button>
      </div>
      {expanded && (
        <>
          {canTestSpeed && (
            <>
              <p className="text-xs text-fg-2">
                {t("profiles.editor.endpointHint")}
              </p>
              {testError && (
                <p role="alert" className="text-xs text-danger-text">
                  {testError}
                </p>
              )}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="flex items-center gap-2 text-xs text-fg-2">
                  <input
                    className="ui-checkbox"
                    type="checkbox"
                    checked={autoSelect}
                    onChange={(event) => onAutoSelectChange(event.target.checked)}
                  />
                  {t("profiles.editor.fastestEndpoint")}
                </label>
                <Button
                  type="button"
                  size="compact"
                  variant="outline"
                  disabled={pending}
                  onClick={() => void testAll()}
                >
                  {t(
                    pending
                      ? "endpointTest.testing"
                      : "endpointTest.testSpeed",
                  )}
                </Button>
              </div>
            </>
          )}
          {entries.length > 0 && (
            <div className="divide-y divide-border rounded-control border border-border bg-surface">
              {entries.map((entry) => (
                <div
                  key={entry}
                  className="flex flex-wrap items-center gap-2 px-2 py-1"
                >
                  <label className="flex min-w-0 flex-1 basis-44 items-center gap-2 text-sm [overflow-wrap:anywhere]">
                    <input
                      type="radio"
                      checked={entry === active}
                      onChange={() => select(entry)}
                      disabled={!parseEndpointUrl(entry).url}
                    />
                    {entry}
                  </label>
                  {resultLabel(entry)}
                  <Button
                    type="button"
                    size="icon-compact"
                    variant="ghost"
                    aria-label={t("common.delete") + " " + entry}
                    onClick={() => remove(entry)}
                  >
                    <X aria-hidden="true" className="h-4 w-4" />
                  </Button>
                </div>
              ))}
            </div>
          )}
          <div className="flex items-center gap-2">
            <Input
              className="min-w-0 flex-1"
              value={candidate}
              aria-invalid={!!addError}
              aria-label={t("endpointTest.addEndpointPlaceholder")}
              placeholder={t("endpointTest.addEndpointPlaceholder")}
              onChange={(event) => {
                setCandidate(event.target.value);
                setAddError("");
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  add();
                }
              }}
            />
            <Button type="button" variant="outline" onClick={add}>
              <Plus aria-hidden="true" className="h-4 w-4" />
              {t("common.add")}
            </Button>
          </div>
          {addError && (
            <p role="alert" className="text-xs text-danger-text">
              {addError}
            </p>
          )}
        </>
      )}
    </div>
  );
}
