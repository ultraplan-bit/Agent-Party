import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertCircle,
  CheckCircle2,
  FileJson,
  FileUp,
  FolderOpen,
  Loader2,
  Upload,
  XCircle,
} from "lucide-react";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { Badge } from "@/components/ui/badge";
import { PageTabs } from "@/components/ui/page-tabs";
import { cpaApi, cpaCredentialsQueryKey } from "@/lib/api/cpa";
import { useImportCpaVertex } from "@/lib/query/cpaAuth";
import {
  parseAndConvertAuthJson,
  type ConvertedAuthCredential,
} from "@/lib/cpa/authJsonConverter";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

export type CpaAuthImportTab = "json" | "vertex";

interface CpaAuthImportDrawerProps {
  activeTab: CpaAuthImportTab | null;
  onClose: () => void;
}

interface UploadItemResult {
  fileName: string;
  label: string;
  ok: boolean;
  error?: string;
}

export function CpaAuthImportDrawer({
  activeTab,
  onClose,
}: CpaAuthImportDrawerProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const importVertex = useImportCpaVertex();
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const [tab, setTab] = useState<CpaAuthImportTab>("json");

  // Auth JSON / Session / Sub2API state
  const [rawText, setRawText] = useState("");
  const [fileItems, setFileItems] = useState<ConvertedAuthCredential[]>([]);
  const [fileError, setFileError] = useState<string | null>(null);
  const [uploading, setUploading] = useState(false);
  const [results, setResults] = useState<UploadItemResult[] | null>(null);

  // Vertex state
  const [filePath, setFilePath] = useState("");
  const [location, setLocation] = useState("us-central1");

  useEffect(() => {
    if (activeTab) {
      setTab(activeTab);
    }
  }, [activeTab]);

  const busy = uploading || importVertex.isPending;

  const parsedFromText = useMemo<{
    items: ConvertedAuthCredential[];
    error: string | null;
  }>(() => {
    if (!rawText.trim()) return { items: [], error: null };
    try {
      return { items: parseAndConvertAuthJson(rawText), error: null };
    } catch (err) {
      return {
        items: [],
        error: extractErrorMessage(err) || "JSON 解析失败",
      };
    }
  }, [rawText]);

  const allItems = useMemo(
    () => [...fileItems, ...parsedFromText.items],
    [fileItems, parsedFromText.items],
  );

  const handleFilesSelected = async (files: FileList | null) => {
    if (!files || files.length === 0) return;
    setFileError(null);
    setResults(null);
    const collected: ConvertedAuthCredential[] = [];
    const errors: string[] = [];

    for (const file of Array.from(files)) {
      try {
        const text = await file.text();
        const items = parseAndConvertAuthJson(text, file.name);
        collected.push(...items);
      } catch (err) {
        errors.push(`${file.name}: ${extractErrorMessage(err)}`);
      }
    }

    if (collected.length > 0) {
      setFileItems((prev) => [...prev, ...collected]);
    }
    if (errors.length > 0) {
      setFileError(errors.join("；"));
    }
  };

  const handleImportJson = async () => {
    if (allItems.length === 0 || uploading) return;
    setUploading(true);
    setResults(null);
    const outcomeList: UploadItemResult[] = [];

    for (const item of allItems) {
      try {
        await cpaApi.uploadCredential(
          item.fileName,
          JSON.stringify(item.authJson, null, 2),
        );
        outcomeList.push({
          fileName: item.fileName,
          label: item.label,
          ok: true,
        });
      } catch (err) {
        outcomeList.push({
          fileName: item.fileName,
          label: item.label,
          ok: false,
          error: extractErrorMessage(err) || "上传失败",
        });
      }
    }

    setResults(outcomeList);
    setUploading(false);

    const okCount = outcomeList.filter((r) => r.ok).length;
    if (okCount > 0) {
      void queryClient.invalidateQueries({ queryKey: cpaCredentialsQueryKey });
      toast.success(
        t("cpaAuth.importJson.summaryToast", {
          ok: okCount,
          total: outcomeList.length,
          defaultValue: `成功导入 ${okCount} / ${outcomeList.length} 条凭据`,
        }),
      );
    } else {
      toast.error(
        t("cpaAuth.importJson.allFailed", {
          defaultValue: "所有凭据导入失败，请查看下方错误详情",
        }),
      );
    }
  };

  const handleBrowseVertex = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (typeof selected === "string" && selected.trim()) {
        setFilePath(selected);
      }
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleImportVertex = async () => {
    if (!filePath.trim()) return;
    try {
      const res = await importVertex.mutateAsync({
        filePath: filePath.trim(),
        location: location.trim() || "us-central1",
      });
      toast.success(
        t("cpaAuth.vertex.importSuccess", {
          project: res.project_id || "",
        }),
      );
      setFilePath("");
      onClose();
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaAuth.vertex.importFailed"),
      );
    }
  };

  const handleClose = () => {
    if (busy) return;
    setRawText("");
    setFileItems([]);
    setFileError(null);
    setResults(null);
    onClose();
  };

  return (
    <Sheet
      open={activeTab !== null}
      onOpenChange={(isOpen) => {
        if (!isOpen) handleClose();
      }}
    >
      <SheetContent width={580} closeLabel={t("common.close")}>
        <SheetHeader>
          <SheetTitle>
            {tab === "vertex"
              ? t("cpaAuth.vertex.title")
              : t("cpaAuth.importJson.title", {
                  defaultValue: "导入 Auth JSON / Session / Sub2API 凭据",
                })}
          </SheetTitle>
          <SheetDescription>
            {tab === "vertex"
              ? t("cpaAuth.vertex.description")
              : t("cpaAuth.importJson.description", {
                  defaultValue:
                    "支持 CPA 原生 Auth JSON、Codex/Claude CLI Session JSON 及 Sub2API OAuth 批量导出，自动转换并通过 /v8/management/credentials 上传。",
                })}
          </SheetDescription>
        </SheetHeader>

        <div className="mt-3 border-b border-border px-5">
          <PageTabs
            aria-label={t("cpaAuth.importJson.title", {
              defaultValue: "导入凭据",
            })}
            value={tab}
            onValueChange={(v) => setTab(v as CpaAuthImportTab)}
            items={[
              {
                value: "json",
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <FileUp className="h-3.5 w-3.5" />
                    Auth / Session / Sub2API
                  </span>
                ),
              },
              {
                value: "vertex",
                label: (
                  <span className="inline-flex items-center gap-1.5">
                    <FileJson className="h-3.5 w-3.5" />
                    Vertex AI
                  </span>
                ),
              },
            ]}
          />
        </div>

        <SheetBody className="space-y-4">
          {tab === "json" && (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".json,application/json"
                  multiple
                  className="hidden"
                  onChange={(e) => {
                    void handleFilesSelected(e.target.files);
                    e.target.value = "";
                  }}
                />
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={uploading}
                  onClick={() => fileInputRef.current?.click()}
                >
                  <FileUp className="h-3.5 w-3.5" />
                  {t("cpaAuth.importJson.chooseFiles", {
                    defaultValue: "选择 JSON 文件（支持多选）",
                  })}
                </Button>
                {fileItems.length > 0 && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    disabled={uploading}
                    onClick={() => setFileItems([])}
                  >
                    {t("cpaAuth.importJson.clearFiles", {
                      defaultValue: `清除已选文件 (${fileItems.length})`,
                    })}
                  </Button>
                )}
              </div>

              <div className="space-y-1.5">
                <label className="text-caption font-medium text-fg-2">
                  {t("cpaAuth.importJson.pasteLabel", {
                    defaultValue:
                      "或直接粘贴 JSON 内容（单对象 / 数组 / Sub2API 导出）",
                  })}
                </label>
                <Textarea
                  value={rawText}
                  disabled={uploading}
                  onChange={(e) => {
                    setRawText(e.target.value);
                    setResults(null);
                  }}
                  rows={8}
                  spellCheck={false}
                  placeholder='{"type":"codex","access_token":"...","refresh_token":"..."}'
                  className="font-mono text-xs"
                />
              </div>

              {(fileError || parsedFromText.error) && (
                <div
                  role="alert"
                  className="flex items-start gap-2 rounded-control border border-danger/40 bg-danger/5 px-3 py-2 text-caption text-danger-text"
                >
                  <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  <span className="break-words">
                    {fileError || parsedFromText.error}
                  </span>
                </div>
              )}

              {allItems.length > 0 && !results && (
                <div className="space-y-2 rounded-panel border border-border bg-subtle/40 p-3">
                  <div className="text-caption font-medium text-fg-1">
                    {t("cpaAuth.importJson.previewTitle", {
                      count: allItems.length,
                      defaultValue: `已解析 ${allItems.length} 条待导入凭据`,
                    })}
                  </div>
                  <div className="space-y-1">
                    {allItems.map((item, idx) => (
                      <div
                        key={`${item.fileName}-${idx}`}
                        className="flex items-center justify-between gap-2 rounded-control bg-surface px-2.5 py-1.5 text-caption"
                      >
                        <div className="min-w-0 flex-1 truncate">
                          <span className="font-medium text-fg-1">
                            {item.label}
                          </span>
                          <span className="ms-2 font-mono text-[11px] text-fg-3">
                            {item.fileName}
                          </span>
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          <Badge
                            variant="outline"
                            className="text-[10px] uppercase"
                          >
                            {item.provider}
                          </Badge>
                          <Badge variant="secondary" className="text-[10px]">
                            {item.sourceFormat}
                          </Badge>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {results && (
                <div className="space-y-2 rounded-panel border border-border bg-subtle/40 p-3">
                  <div className="text-caption font-medium text-fg-1">
                    {t("cpaAuth.importJson.resultTitle", {
                      defaultValue: "导入结果",
                    })}
                  </div>
                  <div className="space-y-1">
                    {results.map((r, idx) => (
                      <div
                        key={`${r.fileName}-${idx}`}
                        className="flex items-start justify-between gap-2 rounded-control bg-surface px-2.5 py-1.5 text-caption"
                      >
                        <div className="flex min-w-0 items-start gap-2">
                          {r.ok ? (
                            <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-success" />
                          ) : (
                            <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-danger-text" />
                          )}
                          <div className="min-w-0">
                            <div className="truncate font-medium text-fg-1">
                              {r.label}
                            </div>
                            {r.error && (
                              <div className="break-words text-[11px] text-danger-text">
                                {r.error}
                              </div>
                            )}
                          </div>
                        </div>
                        <span className="shrink-0 font-mono text-[10px] text-fg-3">
                          {r.fileName}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </>
          )}

          {tab === "vertex" && (
            <div className="space-y-4">
              <div className="space-y-1.5">
                <label className="text-caption font-medium text-fg-2">
                  {t("cpaAuth.vertex.fileLabel")}
                </label>
                <div className="flex items-center gap-2">
                  <Input
                    value={filePath}
                    onChange={(e) => setFilePath(e.target.value)}
                    placeholder={t("cpaAuth.vertex.filePlaceholder")}
                    className="h-8 flex-1 font-mono text-xs"
                    disabled={importVertex.isPending}
                  />
                  <Button
                    variant="neutral"
                    size="compact"
                    disabled={importVertex.isPending}
                    onClick={() => void handleBrowseVertex()}
                  >
                    <FolderOpen className="h-3.5 w-3.5" />
                    {t("cpaAuth.vertex.browse")}
                  </Button>
                </div>
              </div>

              <div className="space-y-1.5">
                <label className="text-caption font-medium text-fg-2">
                  {t("cpaAuth.vertex.locationLabel")}
                </label>
                <Input
                  value={location}
                  onChange={(e) => setLocation(e.target.value)}
                  placeholder="us-central1"
                  className="h-8 font-mono text-xs"
                  disabled={importVertex.isPending}
                />
                <p className="m-0 text-caption text-fg-3">
                  {t("cpaAuth.vertex.locationHint")}
                </p>
              </div>
            </div>
          )}
        </SheetBody>

        <SheetFooter>
          <Button
            variant="neutral"
            size="regular"
            disabled={busy}
            onClick={handleClose}
          >
            {tab === "json" && results
              ? t("common.done", "完成")
              : t("common.cancel")}
          </Button>
          {tab === "json" ? (
            <Button
              variant="solid"
              size="regular"
              disabled={uploading || allItems.length === 0}
              onClick={() => void handleImportJson()}
            >
              {uploading ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Upload className="h-3.5 w-3.5" />
              )}
              {t("cpaAuth.importJson.importButton", {
                count: allItems.length,
                defaultValue: `导入 (${allItems.length})`,
              })}
            </Button>
          ) : (
            <Button
              variant="solid"
              size="regular"
              disabled={importVertex.isPending || !filePath.trim()}
              onClick={() => void handleImportVertex()}
            >
              {importVertex.isPending && (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              )}
              {t("cpaAuth.vertex.importButton")}
            </Button>
          )}
        </SheetFooter>
      </SheetContent>
    </Sheet>
  );
}
