import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import { sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import { useCommittableRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import { codexPresetModelSources } from "@/config/presetModelMetadata";
import {
  fillCodexCatalogModel,
  metadataFilledAnything,
} from "../modelMetadataFill";
import type { CodexCatalogModel } from "@/types";
import type { CodexFieldValues } from "./codexFieldValues";
import type { CodexModelFetch } from "./useCodexModelFetch";
import {
  createCatalogRow,
  withDefaultModelFirst,
  catalogRowsMatchModels,
  reorderCatalogRows,
  CODEX_REASONING_LEVELS,
  type CodexCatalogRow,
} from "./catalogRows";
export const AUTO_REVIEW_DEFAULT = "__codex_default__";
const CODEX_AUTO_REVIEW_MODEL = "codex-auto-review";
export function useCodexCatalog(
  {
    codexBaseUrl,
    catalogModels,
    codexModel,
    onCatalogModelsChange,
    onModelChange,
    subagentModel,
    autoReviewModel,
  }: Pick<
    CodexFieldValues,
    | "codexBaseUrl"
    | "catalogModels"
    | "codexModel"
    | "onCatalogModelsChange"
    | "onModelChange"
    | "subagentModel"
    | "autoReviewModel"
  >,
  {
    fetchedModels,
    fetchedCatalogMetadataRef,
  }: Pick<CodexModelFetch, "fetchedModels" | "fetchedCatalogMetadataRef">,
  firstRowIsDefault: boolean,
  seedDefaultModelWhenEmpty: boolean,
  isChatFormat: boolean,
  isAnthropicFormat: boolean,
) {
  const { t } = useTranslation();
  // 显示用的顺序。挪动默认那一行不算修改：没动过列表时保存仍是原来的顺序。
  const orderCatalogModels = (models: CodexCatalogModel[]) =>
    firstRowIsDefault ? withDefaultModelFirst(models, codexModel) : models;

  // 供应商经常只有 config.toml 里的默认模型，还没有显式 modelCatalog。
  // 先把它作为未提交的编辑行展示，让供应商配置页直接出现完整字段；用户真正编辑后
  // 才回传给父组件并持久化，删除该行也不会在下一次渲染时被自动补回来。
  const autoSeededDefaultModel = useRef<string | null>(
    seedDefaultModelWhenEmpty &&
      firstRowIsDefault &&
      catalogModels.length === 0 &&
      codexModel.trim()
      ? codexModel.trim()
      : null,
  );
  const catalogWasEdited = useRef(false);
  const catalogRowsAreConfigured =
    catalogModels.length > 0 || catalogWasEdited.current;
  const modelsForView = (models: CodexCatalogModel[]) => {
    const ordered = orderCatalogModels(models);
    const seed = autoSeededDefaultModel.current;
    if (
      ordered.length === 0 &&
      seed &&
      !catalogWasEdited.current &&
      codexModel.trim() === seed
    ) {
      return [{ model: seed, displayName: seed }];
    }
    return ordered;
  };

  const [catalogRows, setCatalogRows] = useState<CodexCatalogRow[]>(() =>
    modelsForView(catalogModels).map((m) => createCatalogRow(m)),
  );

  // 记录上次发送给父组件的数据，避免重复触发
  const lastSentModelsRef = useRef<CodexCatalogModel[]>(
    modelsForView(catalogModels),
  );

  // 父 → 子：仅当 prop 数据真的变化（预设切换 / 编辑加载）时才重建 rowId；
  // 同 shape 时保留现有 rowId，避免编辑过程中焦点丢失。
  useEffect(() => {
    const models = modelsForView(catalogModels);
    setCatalogRows((current) => {
      if (catalogRowsMatchModels(current, models)) return current;
      return models.map((m) => createCatalogRow(m));
    });
    // 同步更新 ref，避免父组件传入新数据时子→父 effect 误判为本地修改
    lastSentModelsRef.current = models;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [catalogModels]);

  // 子 → 父：rowId 是视图层概念，不应进入持久化数据；剥离后再回传。
  // 注意：依赖数组不包含 catalogModels，避免父→子更新触发子→父回调形成循环。
  useEffect(() => {
    if (!onCatalogModelsChange) return;
    const next: CodexCatalogModel[] = catalogRows.map(
      ({ rowId: _rowId, ...rest }) => rest,
    );
    // 只有当数据真的变化时才通知父组件
    if (catalogRowsMatchModels(catalogRows, lastSentModelsRef.current)) return;
    catalogWasEdited.current = true;
    lastSentModelsRef.current = next;
    onCatalogModelsChange(next);
  }, [catalogRows, onCatalogModelsChange]);

  // `model` 比列表晚到（编辑加载时父组件先给列表、再从 TOML 读出 `model`）：在当前行上把它
  // 挪到第一行，行 id 不变，也不回传父组件。编辑中 `model` 只会跟着第一行变，这里不会动。
  // 放在子 → 父 effect 之后：同一次渲染里改了的行先回传，再看要不要挪。
  useEffect(() => {
    if (!firstRowIsDefault) return;
    const ordered = withDefaultModelFirst(catalogRows, codexModel);
    if (ordered === catalogRows) return;
    lastSentModelsRef.current = ordered.map(
      ({ rowId: _rowId, ...rest }) => rest,
    );
    setCatalogRows(ordered);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [codexModel, firstRowIsDefault]);
  const fillModelMetadata = useModelMetadataFill({
    baseUrl: codexBaseUrl,
    presets: codexPresetModelSources,
    prefetch: fetchedModels.length > 0,
  });
  // 补全要在「改模型名」提交后立刻读到那一行，所以这两处经 ref 同步提交。
  const [catalogRowsRef, commitCatalogRows] = useCommittableRef(
    catalogRows,
    setCatalogRows,
  );

  // 按模型名补上这一行已知的窗口、档位和模态（只补空着的）。
  const fillCatalogRowMetadata = useCallback(
    (rowId: string, modelId: string, silent?: boolean) =>
      fillModelMetadata(
        modelId,
        (metadata) => {
          const rows = catalogRowsRef.current;
          const current = rows.find((row) => row.rowId === rowId);
          if (current?.model.trim() !== modelId) return false;
          const filled = fillCodexCatalogModel(
            current,
            metadata,
            CODEX_REASONING_LEVELS,
          );
          if (!metadataFilledAnything(current, filled)) return false;
          commitCatalogRows(
            rows.map((row) => (row.rowId === rowId ? filled : row)),
          );
          return true;
        },
        { silent },
      ),
    [catalogRowsRef, commitCatalogRows, fillModelMetadata],
  );

  // 第一行就是 `model`（加载时已挪到最前面）：它不在列表里时没有这样的行；没填时保存会用
  // 第一行。
  const trimmedDefaultModel = codexModel.trim();
  const defaultRowIndex = trimmedDefaultModel
    ? catalogRows.findIndex((row) => row.model.trim() === trimmedDefaultModel)
    : 0;
  // 默认模型那一行就代表 `model`：改它的名字、删掉它，`model` 当场跟着变。没有这样的行时
  // 是 -1。
  const linkedDefaultIndex =
    firstRowIsDefault && trimmedDefaultModel ? defaultRowIndex : -1;

  // 列表从空变成有行时，当前默认模型排第一行（已在新增的行里就挪到最前，否则补一行），
  // 默认模型框随之隐藏，默认值不会悄悄换掉。
  const seedWithDefaultModel = useCallback(
    (additions: CodexCatalogRow[]): CodexCatalogRow[] => {
      if (!firstRowIsDefault || !trimmedDefaultModel) return additions;
      const ordered = withDefaultModelFirst(additions, trimmedDefaultModel);
      if (ordered[0]?.model.trim() === trimmedDefaultModel) return ordered;
      return [
        createCatalogRow({
          model: trimmedDefaultModel,
          displayName: trimmedDefaultModel,
        }),
        ...additions,
      ];
    },
    [firstRowIsDefault, trimmedDefaultModel],
  );

  const handleAddCatalogRow = useCallback(() => {
    if (!onCatalogModelsChange) return;
    const rows = catalogRowsRef.current;
    const added =
      rows.length === 0
        ? seedWithDefaultModel([createCatalogRow()])
        : [createCatalogRow()];
    commitCatalogRows([...rows, ...added]);
    for (const row of added) {
      if (row.model) fillCatalogRowMetadata(row.rowId, row.model);
    }
  }, [
    catalogRowsRef,
    commitCatalogRows,
    fillCatalogRowMetadata,
    onCatalogModelsChange,
    seedWithDefaultModel,
  ]);

  const handleUpdateCatalogRow = useCallback(
    (index: number, patch: Partial<CodexCatalogModel>) => {
      if (patch.model !== undefined && index === linkedDefaultIndex) {
        onModelChange?.(patch.model);
      }
      setCatalogRows((current) =>
        current.map((row, i) => (i === index ? { ...row, ...patch } : row)),
      );
    },
    [linkedDefaultIndex, onModelChange],
  );

  const handleSelectFetchedCatalogModel = useCallback(
    (rowId: string, modelId: string) => {
      const rows = catalogRowsRef.current;
      if (rows.findIndex((row) => row.rowId === rowId) === linkedDefaultIndex) {
        onModelChange?.(modelId);
      }
      commitCatalogRows(
        rows.map((row) =>
          row.rowId === rowId
            ? {
                ...row,
                model: modelId,
                displayName: row.displayName?.trim()
                  ? row.displayName
                  : modelId,
              }
            : row,
        ),
      );
      fillCatalogRowMetadata(rowId, modelId);
    },
    [
      catalogRowsRef,
      commitCatalogRows,
      fillCatalogRowMetadata,
      linkedDefaultIndex,
      onModelChange,
    ],
  );

  const handleRemoveCatalogRow = useCallback(
    (index: number) => {
      if (index === linkedDefaultIndex) {
        const next = catalogRows
          .filter((_, i) => i !== index)
          .map((row) => row.model.trim())
          .find(Boolean);
        // 删光了就留着 `model`：列表为空时发布的正是它。
        if (next) onModelChange?.(next);
      }
      setCatalogRows((current) => current.filter((_, i) => i !== index));
    },
    [catalogRows, linkedDefaultIndex, onModelChange],
  );

  const catalogDragSensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  );

  // 拖动换行序：第一行就是默认模型，换到最前面的那一行当场成为新的 `model`。
  const handleCatalogDragEnd = useCallback(
    ({ active, over }: DragEndEvent) => {
      if (!over) return;
      const result = reorderCatalogRows(
        catalogRowsRef.current,
        String(active.id),
        String(over.id),
        linkedDefaultIndex >= 0 ? trimmedDefaultModel : null,
      );
      if (!result) return;
      if (result.defaultModel) onModelChange?.(result.defaultModel);
      commitCatalogRows(result.rows);
    },
    [
      catalogRowsRef,
      commitCatalogRows,
      linkedDefaultIndex,
      onModelChange,
      trimmedDefaultModel,
    ],
  );

  // 显式选择时，即使原默认模型不在列表中也要一起更新 model。
  const handleSetDefaultModel = useCallback(
    (modelId: string) => {
      if (!firstRowIsDefault) return;
      const model = modelId.trim();
      if (!model || model === trimmedDefaultModel) return;
      onModelChange?.(model);
      commitCatalogRows(withDefaultModelFirst(catalogRowsRef.current, model));
    },
    [
      catalogRowsRef,
      commitCatalogRows,
      firstRowIsDefault,
      onModelChange,
      trimmedDefaultModel,
    ],
  );

  // 按弹窗里的勾选增删列表行：留下的行原样不动，新勾的追加到末尾并补参数。
  const handleApplyFetchedCatalogRows = useCallback(
    ({ add, remove }: FetchedModelSelection) => {
      const current = catalogRowsRef.current;
      const removed = new Set(remove);
      const kept = current.filter((row) => !removed.has(row.model.trim()));
      const configured = new Set(kept.map((row) => row.model.trim()));
      const picked = add
        .filter((id) => !configured.has(id))
        .map((id) =>
          createCatalogRow({
            model: id,
            displayName: id,
            ...fetchedCatalogMetadataRef.current.get(id),
          }),
        );
      const additions =
        current.length === 0 ? seedWithDefaultModel(picked) : picked;
      const next = [...kept, ...additions];
      // 默认模型那一行被取消：和删行一样改用新的第一行；删光了就留着 `model`。
      if (linkedDefaultIndex >= 0 && removed.has(trimmedDefaultModel)) {
        const first = next.map((row) => row.model.trim()).find(Boolean);
        if (first) onModelChange?.(first);
      }
      commitCatalogRows(next);
      // 弹窗里已经显示过这些参数，补完不再提示。
      for (const row of additions) {
        fillCatalogRowMetadata(row.rowId, row.model, true);
      }
    },
    [
      catalogRowsRef,
      commitCatalogRows,
      fillCatalogRowMetadata,
      linkedDefaultIndex,
      onModelChange,
      seedWithDefaultModel,
      trimmedDefaultModel,
    ],
  );

  // 默认模型下拉建议 = 模型映射的"实际请求模型"列 ∪ 拉取到的 /models 列表
  const defaultModelSuggestions = useMemo<FetchedModel[]>(() => {
    const seen = new Set<string>();
    const suggestions: FetchedModel[] = [];
    for (const row of catalogRows) {
      const id = row.model.trim();
      if (!id || seen.has(id)) continue;
      seen.add(id);
      suggestions.push({
        id,
        ownedBy: t("codexConfig.modelListTitle", {
          defaultValue: "模型列表",
        }),
      });
    }
    for (const model of fetchedModels) {
      if (seen.has(model.id)) continue;
      seen.add(model.id);
      suggestions.push(model);
    }
    return suggestions;
  }, [catalogRows, fetchedModels, t]);

  // 填了映射时才提示"默认模型不在映射中"（无映射的供应商本来就直接请求任意模型名）
  const isDefaultModelOutsideCatalog =
    catalogRows.length > 0 &&
    !!trimmedDefaultModel &&
    !catalogRows.some((row) => row.model.trim() === trimmedDefaultModel);

  const handleAddDefaultModelToCatalog = useCallback(() => {
    if (!onCatalogModelsChange || !trimmedDefaultModel) return;
    const row = createCatalogRow({
      model: trimmedDefaultModel,
      displayName: trimmedDefaultModel,
    });
    // 默认模型排第一位。
    const rows = catalogRowsRef.current;
    commitCatalogRows(firstRowIsDefault ? [row, ...rows] : [...rows, row]);
    fillCatalogRowMetadata(row.rowId, trimmedDefaultModel);
  }, [
    catalogRowsRef,
    commitCatalogRows,
    fillCatalogRowMetadata,
    firstRowIsDefault,
    onCatalogModelsChange,
    trimmedDefaultModel,
  ]);

  // 自动审批模型只能选列表里的：审批请求和主对话发给同一家，后端也只写目录里有的模型。
  const autoReviewChoices = useMemo(() => {
    if (!catalogRowsAreConfigured) return [];
    const seen = new Set<string>();
    const choices: { model: string; label: string }[] = [];
    for (const row of catalogRows) {
      const model = row.model.trim();
      if (!model || seen.has(model)) continue;
      seen.add(model);
      choices.push({ model, label: row.displayName?.trim() || model });
    }
    return choices;
  }, [catalogRows, catalogRowsAreConfigured]);
  const trimmedAutoReviewModel = autoReviewModel.trim();
  const autoReviewSelectValue = autoReviewChoices.some(
    (choice) => choice.model === trimmedAutoReviewModel,
  )
    ? trimmedAutoReviewModel
    : AUTO_REVIEW_DEFAULT;
  // 不写覆盖时 Codex 先找目录里的 codex-auto-review：没有列表（用 Codex 自带的列表）或列表里
  // 就有它时用它，否则由主模型自己审批。
  const autoReviewDefaultIsCodex =
    autoReviewChoices.length === 0 ||
    autoReviewChoices.some(
      (choice) => choice.model === CODEX_AUTO_REVIEW_MODEL,
    );

  // 子代理模型不在模型映射里：Codex 拿不到它的窗口和推理档位；经路由转成 Chat / Anthropic
  // 协议时还会被换成默认模型（转换路径只放行映射里的模型）。没有映射、走原生 Responses 的
  // 供应商直接请求任意模型名，不提示。
  const trimmedSubagentModel = subagentModel.trim();
  const isSubagentModelOutsideCatalog =
    !!trimmedSubagentModel &&
    (catalogRowsAreConfigured || isChatFormat || isAnthropicFormat) &&
    !catalogRows.some((row) => row.model.trim() === trimmedSubagentModel);

  const handleAddSubagentModelToCatalog = useCallback(() => {
    if (!onCatalogModelsChange || !trimmedSubagentModel) return;
    const rows = catalogRowsRef.current;
    const added: CodexCatalogRow[] = [];
    // 映射原本为空时默认模型也一起加进去，不然加完它就成了映射外的模型。
    if (
      rows.length === 0 &&
      trimmedDefaultModel &&
      trimmedDefaultModel !== trimmedSubagentModel
    ) {
      added.push(
        createCatalogRow({
          model: trimmedDefaultModel,
          displayName: trimmedDefaultModel,
        }),
      );
    }
    added.push(
      createCatalogRow({
        model: trimmedSubagentModel,
        displayName: trimmedSubagentModel,
      }),
    );
    commitCatalogRows([...rows, ...added]);
    for (const row of added) fillCatalogRowMetadata(row.rowId, row.model);
  }, [
    catalogRowsRef,
    commitCatalogRows,
    fillCatalogRowMetadata,
    onCatalogModelsChange,
    trimmedDefaultModel,
    trimmedSubagentModel,
  ]);

  return {
    catalogRows,
    catalogDragSensors,
    handleCatalogDragEnd,
    handleSetDefaultModel:
      firstRowIsDefault && onModelChange ? handleSetDefaultModel : undefined,
    defaultRowId: catalogRows[linkedDefaultIndex]?.rowId,
    handleAddCatalogRow,
    handleUpdateCatalogRow,
    handleSelectFetchedCatalogModel,
    handleRemoveCatalogRow,
    handleApplyFetchedCatalogRows,
    defaultModelSuggestions,
    trimmedDefaultModel,
    isDefaultModelOutsideCatalog,
    handleAddDefaultModelToCatalog,
    autoReviewChoices,
    autoReviewSelectValue,
    autoReviewDefaultIsCodex,
    isSubagentModelOutsideCatalog,
    handleAddSubagentModelToCatalog,
  };
}
export type CodexCatalog = ReturnType<typeof useCodexCatalog>;
