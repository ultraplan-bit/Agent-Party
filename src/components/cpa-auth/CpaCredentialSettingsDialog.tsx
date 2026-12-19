import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, Plus, Trash2 } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { Checkbox } from "@/components/ui/checkbox";
import type {
  CpaCredential,
  CpaCredentialFieldPatch,
  CpaCredentialModelAlias,
} from "@/lib/api/cpaManagement";
import {
  useCpaCredentialDetails,
  usePatchCpaCredentialFields,
} from "@/lib/query/cpaAuth";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaCredentialSettingsDialogProps {
  credential: CpaCredential | null;
  onClose: () => void;
}

interface AliasDraft {
  name: string;
  alias: string;
  forceMapping: boolean;
  fork: boolean;
}

export function CpaCredentialSettingsDialog({
  credential,
  onClose,
}: CpaCredentialSettingsDialogProps) {
  const { t } = useTranslation();
  const details = useCpaCredentialDetails(
    credential?.name ?? null,
    Boolean(credential),
  );
  const patchFields = usePatchCpaCredentialFields();
  const canEdit = Boolean(credential) && details.isSuccess;
  const fieldsDisabled = !canEdit || patchFields.isPending;

  const [prefix, setPrefix] = useState("");
  const [priority, setPriority] = useState("");
  const [weight, setWeight] = useState("");
  const [requestRetry, setRequestRetry] = useState("");
  const [proxyUrl, setProxyUrl] = useState("");
  const [note, setNote] = useState("");
  const [excludedModelsText, setExcludedModelsText] = useState("");
  const [aliases, setAliases] = useState<AliasDraft[]>([]);

  useEffect(() => {
    if (!credential) return;
    const d = details.data;
    setPrefix(d?.prefix ?? "");
    setPriority(
      d?.priority != null
        ? String(d.priority)
        : credential.priority != null
          ? String(credential.priority)
          : "",
    );
    setWeight(
      d?.weight != null
        ? String(d.weight)
        : credential.weight != null
          ? String(credential.weight)
          : "",
    );
    setRequestRetry(
      d?.request_retry != null
        ? String(d.request_retry)
        : credential.request_retry != null
          ? String(credential.request_retry)
          : "",
    );
    setProxyUrl(d?.proxy_url ?? "");
    setNote(d?.note ?? credential.note ?? "");
    setExcludedModelsText((d?.excluded_models ?? []).join("\n"));
    setAliases(
      (d?.model_aliases ?? []).map((item) => ({
        name: item.name ?? "",
        alias: item.alias ?? "",
        forceMapping: Boolean(item["force-mapping"]),
        fork: Boolean(item.fork),
      })),
    );
  }, [credential, details.data]);

  const handleSave = async () => {
    if (!credential) return;

    const patch: CpaCredentialFieldPatch = {
      prefix: prefix.trim(),
      proxy_url: proxyUrl.trim(),
      note: note.trim(),
    };

    if (priority.trim() === "") {
      patch.priority = 0;
    } else {
      const parsed = Number.parseInt(priority.trim(), 10);
      if (!Number.isInteger(parsed)) {
        toast.error(t("cpaAuth.settings.invalidNumber"));
        return;
      }
      patch.priority = parsed;
    }

    if (weight.trim() === "") {
      patch.weight = null;
    } else {
      const parsed = Number.parseInt(weight.trim(), 10);
      if (!Number.isInteger(parsed) || parsed <= 0) {
        toast.error(t("cpaAuth.settings.invalidWeight"));
        return;
      }
      patch.weight = parsed;
    }

    if (requestRetry.trim() === "") {
      patch.request_retry = null;
    } else {
      const parsed = Number.parseInt(requestRetry.trim(), 10);
      if (!Number.isInteger(parsed) || parsed < 0) {
        toast.error(t("cpaAuth.settings.invalidNumber"));
        return;
      }
      patch.request_retry = parsed;
    }

    const excludedList = excludedModelsText
      .split(/[\n,]/)
      .map((s) => s.trim())
      .filter(Boolean);
    patch.excluded_models = excludedList;

    const cleanAliases: CpaCredentialModelAlias[] = aliases
      .filter((a) => a.name.trim() && a.alias.trim())
      .map((a) => ({
        name: a.name.trim(),
        alias: a.alias.trim(),
        ...(a.forceMapping ? { "force-mapping": true } : {}),
        ...(a.fork ? { fork: true } : {}),
      }));
    patch.model_aliases = cleanAliases;

    try {
      await patchFields.mutateAsync({ name: credential.name, patch });
      toast.success(t("cpaAuth.settings.saved"));
      onClose();
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.settings.saveFailed"),
      );
    }
  };

  return (
    <Dialog
      open={Boolean(credential)}
      onOpenChange={(open) => {
        if (!open && !patchFields.isPending) onClose();
      }}
    >
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{t("cpaAuth.settings.title")}</DialogTitle>
          <DialogDescription>
            {credential?.email || credential?.account || credential?.name}
          </DialogDescription>
        </DialogHeader>

        <div className="max-h-[65vh] space-y-4 overflow-y-auto px-6 py-2">
          {details.isPending && (
            <div className="flex items-center gap-2 text-caption text-fg-2">
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              <span>{t("common.loading")}</span>
            </div>
          )}
          {details.isError && (
            <div role="alert" className="space-y-2 text-caption text-danger-text">
              <p className="m-0">
                {extractErrorMessage(details.error) ||
                  t("cpaAuth.settings.loadFailed")}
              </p>
              <Button
                type="button"
                size="compact"
                variant="neutral"
                onClick={() => void details.refetch()}
              >
                {t("common.retry")}
              </Button>
            </div>
          )}

          <div className="grid grid-cols-2 gap-3">
            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.prefix")}
              </label>
              <Input
                value={prefix}
                onChange={(e) => setPrefix(e.target.value)}
                disabled={fieldsDisabled}
                placeholder="e.g. work"
                className="h-8 font-mono text-xs"
              />
              <p className="m-0 text-[11px] text-fg-3">
                {t("cpaAuth.settings.prefixHint")}
              </p>
            </div>

            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.note")}
              </label>
              <Input
                value={note}
                onChange={(e) => setNote(e.target.value)}
                disabled={fieldsDisabled}
                placeholder={t("cpaAuth.settings.notePlaceholder")}
                className="h-8 text-xs"
              />
            </div>

            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.priority")}
              </label>
              <Input
                type="number"
                value={priority}
                onChange={(e) => setPriority(e.target.value)}
                disabled={fieldsDisabled}
                placeholder="0"
                className="h-8 font-mono text-xs"
              />
            </div>

            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.weight")}
              </label>
              <Input
                type="number"
                min={1}
                value={weight}
                onChange={(e) => setWeight(e.target.value)}
                disabled={fieldsDisabled}
                placeholder="1"
                className="h-8 font-mono text-xs"
              />
            </div>

            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.requestRetry")}
              </label>
              <Input
                type="number"
                min={0}
                value={requestRetry}
                onChange={(e) => setRequestRetry(e.target.value)}
                disabled={fieldsDisabled}
                placeholder={t("cpaAuth.settings.inheritGlobal")}
                className="h-8 font-mono text-xs"
              />
            </div>

            <div className="space-y-1">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.proxyUrl")}
              </label>
              <Input
                value={proxyUrl}
                onChange={(e) => setProxyUrl(e.target.value)}
                disabled={fieldsDisabled}
                placeholder="http://127.0.0.1:7890"
                className="h-8 font-mono text-xs"
              />
            </div>
          </div>

          <div className="space-y-1">
            <label className="text-caption font-medium text-fg-2">
              {t("cpaAuth.settings.excludedModels")}
            </label>
            <Textarea
              value={excludedModelsText}
              onChange={(e) => setExcludedModelsText(e.target.value)}
              disabled={fieldsDisabled}
              placeholder={t("cpaAuth.settings.excludedModelsPlaceholder")}
              rows={2}
              className="font-mono text-xs"
            />
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-caption font-medium text-fg-2">
                {t("cpaAuth.settings.modelAliases")}
              </label>
              <Button
                variant="neutral"
                size="compact"
                type="button"
                disabled={fieldsDisabled}
                onClick={() =>
                  setAliases((prev) => [
                    ...prev,
                    { name: "", alias: "", forceMapping: false, fork: false },
                  ])
                }
              >
                <Plus className="h-3.5 w-3.5" />
                {t("cpaAuth.settings.addAlias")}
              </Button>
            </div>

            {aliases.length === 0 ? (
              <p className="m-0 text-caption text-fg-3">
                {t("cpaAuth.settings.noAliases")}
              </p>
            ) : (
              <div className="space-y-2">
                {aliases.map((row, idx) => (
                  <div
                    key={idx}
                    className="flex flex-wrap items-center gap-2 rounded-control border border-border bg-subtle p-2"
                  >
                    <Input
                      value={row.name}
                      onChange={(e) =>
                        setAliases((prev) =>
                          prev.map((item, i) =>
                            i === idx ? { ...item, name: e.target.value } : item,
                          ),
                        )
                      }
                      disabled={fieldsDisabled}
                      placeholder={t("cpaAuth.settings.upstreamModel")}
                      className="h-7 min-w-[140px] flex-1 font-mono text-xs"
                    />
                    <span className="text-caption text-fg-3">→</span>
                    <Input
                      value={row.alias}
                      onChange={(e) =>
                        setAliases((prev) =>
                          prev.map((item, i) =>
                            i === idx
                              ? { ...item, alias: e.target.value }
                              : item,
                          ),
                        )
                      }
                      disabled={fieldsDisabled}
                      placeholder={t("cpaAuth.settings.publicAlias")}
                      className="h-7 min-w-[140px] flex-1 font-mono text-xs"
                    />
                    <label className="flex items-center gap-1 text-[11px] text-fg-2">
                      <Checkbox
                        checked={row.forceMapping}
                        disabled={fieldsDisabled}
                        onCheckedChange={(c) =>
                          setAliases((prev) =>
                            prev.map((item, i) =>
                              i === idx
                                ? { ...item, forceMapping: c === true }
                                : item,
                            ),
                          )
                        }
                      />
                      <span>force</span>
                    </label>
                    <label className="flex items-center gap-1 text-[11px] text-fg-2">
                      <Checkbox
                        checked={row.fork}
                        disabled={fieldsDisabled}
                        onCheckedChange={(c) =>
                          setAliases((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, fork: c === true } : item,
                            ),
                          )
                        }
                      />
                      <span>fork</span>
                    </label>
                    <Button
                      variant="ghost"
                      size="icon-compact"
                      type="button"
                      disabled={fieldsDisabled}
                      aria-label={t("common.delete")}
                      onClick={() =>
                        setAliases((prev) => prev.filter((_, i) => i !== idx))
                      }
                    >
                      <Trash2 className="h-3.5 w-3.5 text-danger-text" />
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>

        <DialogFooter>
          <Button
            variant="neutral"
            size="regular"
            disabled={patchFields.isPending}
            onClick={onClose}
          >
            {t("common.cancel")}
          </Button>
          <Button
            variant="solid"
            size="regular"
            disabled={fieldsDisabled}
            onClick={() => void handleSave()}
          >
            {patchFields.isPending && (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            )}
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
