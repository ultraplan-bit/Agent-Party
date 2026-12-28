import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { FormLabel } from "@/components/ui/form";
import { Plus } from "lucide-react";
import { FetchedModelPicker } from "../FetchedModelPicker";
import { ModelFetchHint } from "../ModelFetchHint";
import { codexPresetModelSources } from "@/config/presetModelMetadata";
import type { CodexFieldValues } from "./codexFieldValues";
import type { CodexCatalog } from "./useCodexCatalog";
import type { CodexModelFetch } from "./useCodexModelFetch";
import { CodexCatalogRows } from "./CodexCatalogRows";
export function CodexCatalogSection({
  variant,
  codexBaseUrl,
  catalog,
  modelFetch,
}: {
  variant: CodexFieldValues["variant"];
  codexBaseUrl: string;
  catalog: CodexCatalog;
  modelFetch: Pick<
    CodexModelFetch,
    | "fetchedModels"
    | "isFetchingModels"
    | "handleFetchModels"
    | "fetchUnavailable"
  >;
}) {
  const { t } = useTranslation();
  const {
    catalogRows,
    handleApplyFetchedCatalogRows,
    handleAddCatalogRow,
    isDefaultModelOutsideCatalog,
    trimmedDefaultModel,
    handleAddDefaultModelToCatalog,
  } = catalog;
  const { fetchedModels, isFetchingModels, handleFetchModels } = modelFetch;
  const renderCatalogActionButtons = (onAdd: () => void, addLabel: string) => (
    <div className="flex gap-1">
      <FetchedModelPicker
        models={fetchedModels}
        configuredModelIds={catalogRows.map((row) => row.model)}
        onApply={handleApplyFetchedCatalogRows}
        onFetch={handleFetchModels}
        isFetching={isFetchingModels}
        retry={modelFetch.fetchUnavailable}
        openOnFetch={false}
        metadataSource={{
          baseUrl: codexBaseUrl,
          presets: codexPresetModelSources,
        }}
      />
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={onAdd}
        className="h-7 gap-1"
      >
        <Plus className="h-3.5 w-3.5" />
        {addLabel}
      </Button>
    </div>
  );
  const defaultModelNotInListNotice = isDefaultModelOutsideCatalog && (
    <p className="flex flex-wrap items-center gap-x-2 text-xs leading-relaxed text-fg-2">
      {t("codexConfig.defaultModelNotInList", {
        model: trimmedDefaultModel,
        defaultValue:
          "默认模型 {{model}} 不在列表里：Codex 默认仍请求它，但 /model 里没有这一项。",
      })}
      <Button
        type="button"
        variant="link"
        size="sm"
        className="h-auto p-0 text-xs"
        onClick={handleAddDefaultModelToCatalog}
      >
        {t("codexConfig.addToModelList", {
          defaultValue: "加入列表",
        })}
      </Button>
    </p>
  );

  const renderCatalogRows = () => (
    <CodexCatalogRows {...catalog} fetchedModels={fetchedModels} />
  );
  if (variant === "stack")
    return (
      <div className="space-y-3">
        <div className="space-y-1">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-0.5">
              <FormLabel>
                {t("codexConfig.modelListTitle", {
                  defaultValue: "模型列表",
                })}
              </FormLabel>
              <HelpTip
                title={t("codexConfig.modelListTitle", {
                  defaultValue: "模型列表",
                })}
              >
                {t("codexConfig.stackModelDefaultHelp", {
                  defaultValue:
                    "这些模型会出现在 Codex 的 /model 里，选中后请求直达这家。第一行是默认模型：这家被设为默认时，Codex 默认用它。",
                })}
              </HelpTip>
            </div>
            {renderCatalogActionButtons(
              handleAddCatalogRow,
              t("codexConfig.addCatalogModel", {
                defaultValue: "手动添加",
              }),
            )}
          </div>
          <p className="text-xs leading-relaxed text-fg-2">
            {t("codexConfig.modelListHint", {
              defaultValue: "修改后需要重启 Codex。",
            })}
          </p>
        </div>
        {modelFetch.fetchUnavailable && <ModelFetchHint />}
        {defaultModelNotInListNotice}
        {catalogRows.length > 0 ? (
          renderCatalogRows()
        ) : (
          <p className="text-xs leading-relaxed text-fg-2">
            {t("codexConfig.modelListEmpty", {
              defaultValue: "未配置模型：聚合模式下只发布下面的默认模型。",
            })}
          </p>
        )}
      </div>
    );
  return (
    <div className="space-y-3">
      <div className="space-y-1">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-0.5">
            <FormLabel>
              {t("codexConfig.modelListTitle", {
                defaultValue: "模型列表",
              })}
            </FormLabel>
            <HelpTip
              title={t("codexConfig.modelListTitle", {
                defaultValue: "模型列表",
              })}
            >
              {t("codexConfig.modelListDefaultHelp", {
                defaultValue:
                  "这些模型会出现在 Codex 的 /model 里，第一行是默认模型。每行的显示名、上下文窗口和思考等级都会应用；匹配官方模型时会保留 Codex 提供的其他能力信息。",
              })}
            </HelpTip>
          </div>
          {renderCatalogActionButtons(
            handleAddCatalogRow,
            t("codexConfig.addCatalogModel", {
              defaultValue: "手动添加",
            }),
          )}
        </div>
        <p className="text-xs leading-relaxed text-fg-2">
          {t("codexConfig.modelListHint", {
            defaultValue: "修改后需要重启 Codex。",
          })}
        </p>
      </div>

      {modelFetch.fetchUnavailable && <ModelFetchHint />}
      {defaultModelNotInListNotice}
      {catalogRows.length > 0 && renderCatalogRows()}
    </div>
  );
}
