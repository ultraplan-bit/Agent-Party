import type { TFunction } from "i18next";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import {
  boundWorkBuddyAccountId,
  isWorkBuddyOfficial,
  type WorkBuddyOfficialState,
} from "@/components/providers/workbuddyOfficial";
import { isOfficialAccount } from "@/utils/providerCapabilities";
import { appHas } from "@/config/appSpecs";
import type {
  CardButton,
  CardChip,
  CardMenuItem,
  CardPresentation,
  ProviderSection,
} from "../presentation";

// ─── 共存式应用（OpenCode / OpenClaw / Hermes / Pi / MiniMax Code / Kimi）─────

interface AdditiveInput {
  app: AppId;
  t: TFunction;
  providers: Provider[];
  isInConfig: (provider: Provider) => boolean;
  /** OpenCode：当前启用的 OMO / OMO Slim */
  currentOmoId?: string | null;
  currentOmoSlimId?: string | null;
  /** OpenClaw / OpenCode：默认模型属于哪家、它的模型名 */
  defaultModel?: { providerId: string; model: string } | null;
  /** OpenClaw / OpenCode：每家可选的模型 */
  defaultModelOptions?: (provider: Provider) => { id: string; name?: string }[];
  /** Hermes：model.provider 指向的那家 */
  hermesCurrentId?: string | null;
  isHermesManaged?: (provider: Provider) => boolean;
  /** Pi / Oh My Pi：读不到当前配置时一律不能改 */
  piStateUnavailable?: boolean;
  /** Kimi：原生 default_model 别名所属的供应商。 */
  kimiCurrentId?: string | null;
  /** WorkBuddy 官方登录卡：已收录账号、当前登录、是否在运行 */
  workbuddyOfficial?: WorkBuddyOfficialState;
  /** Copilot CLI：settings.json 的 `model`（`<卡片 id>/<模型>`）所属的自带模型卡。 */
  copilotDefaultId?: string | null;
  /** 「已添加」里列表外另画的卡（DSH 的 DeepSeek 账号卡），计入标题数字 */
  extraAdded?: number;
  actions: {
    add: (provider: Provider) => void;
    remove: (provider: Provider) => void;
    disableOmo: (provider: Provider) => void;
    setDefault: (provider: Provider, modelId?: string) => void;
    /** WorkBuddy 官方登录卡的「添加」：把 WorkBuddy 的登录切到卡片绑定的账号 */
    switchAccount?: (provider: Provider) => void;
    /** Copilot CLI 官方卡的主按钮 */
    openTerminal?: (provider: Provider) => void;
  };
}

/**
 * WorkBuddy 官方登录卡：和模型卡一样分进「已添加 / 可添加」，但同一时间只有一张在「已添加」——
 * 绑定的账号就是 WorkBuddy 现在登着的号。「添加」= 把 WorkBuddy 的登录切到这张卡的账号（要先退出
 * WorkBuddy），原来那张自动回到「可添加」。WorkBuddy 只能登一个号，在用的那张不能单独「移除」
 * （不登出、不改凭据），按钮禁用并说明添加另一张即可切换。官方卡从不写进 models.json。
 */
function workbuddyOfficialCard(
  input: AdditiveInput,
  p: Provider,
): { added: boolean; presentation: CardPresentation } {
  const { t } = input;
  const state = input.workbuddyOfficial;
  const bound = boundWorkBuddyAccountId(p);
  const missing =
    !bound || (state?.accountIds != null && !state.accountIds.has(bound));
  const current = !missing && bound === state?.currentAccountId;
  const chips: CardChip[] = [
    {
      key: "official",
      label: t("providerCard.chip.official"),
      tone: "outline",
    },
  ];
  if (missing) {
    chips.push({
      key: "accountMissing",
      label: bound
        ? t("workbuddy.official.accountDeletedChip")
        : t("workbuddy.official.accountUnsetChip"),
      tone: "warning",
    });
  }
  if (current) {
    return {
      added: true,
      presentation: {
        chips,
        buttons: [
          {
            key: "remove",
            label: t("providerCard.action.remove"),
            onClick: () => undefined,
            disabledReason: t("workbuddy.official.onlyOne"),
          },
        ],
      },
    };
  }
  return {
    added: false,
    presentation: {
      chips,
      buttons: [
        {
          key: "add",
          label: t("providerCard.action.add"),
          onClick: () => input.actions.switchAccount?.(p),
          disabledReason: missing
            ? bound
              ? t("workbuddy.official.accountDeleted")
              : t("workbuddy.official.accountUnset")
            : state?.running
              ? t("workbuddy.official.quitFirst")
              : state?.switching
                ? t("workbuddy.official.switching")
                : undefined,
        },
      ],
    },
  };
}

export function buildAdditiveSections(input: AdditiveInput): ProviderSection[] {
  const { app, t, providers, actions } = input;
  const added: ProviderSection["items"] = [];
  const available: ProviderSection["items"] = [];
  // Copilot CLI 的官方卡：仍是启动式（只有「打开终端」），并进「已添加」排在最前
  const official: ProviderSection["items"] = [];
  const piBlocked =
    appHas(app, "piFamily") && input.piStateUnavailable
      ? t(`${app}.current.stateUnavailableHint`)
      : undefined;

  for (const p of providers) {
    const chips: CardChip[] = [];
    if (app === "workbuddy" && isWorkBuddyOfficial(p)) {
      const card = workbuddyOfficialCard(input, p);
      (card.added ? added : available).push({
        provider: p,
        presentation: card.presentation,
      });
      continue;
    }
    if (app === "copilot") {
      if (isOfficialAccount(app, p)) {
        // 官方卡用 Copilot CLI 自己的 GitHub 登录，不写任何文件：没有添加 / 移除，
        // 主操作就是「打开终端」，哪张都能删
        official.push({
          provider: p,
          presentation: {
            chips: [
              {
                key: "official",
                label: t("providerCard.chip.official"),
                tone: "outline",
              },
            ],
            buttons: [
              {
                key: "openTerminal",
                label: t("provider.openTerminalWithProvider"),
                onClick: () => actions.openTerminal?.(p),
              },
            ],
          },
        });
        continue;
      }
      // 自带模型卡：「添加」写进 Copilot 的 providers.json，「移除」只删这一家的条目。
      // 默认那家（settings.json 的 model 指向它）不能移除、不能删；Copilot 里换默认模型用 /model
      const live = input.isInConfig(p);
      const isDefault = live && p.id === input.copilotDefaultId;
      (live ? added : available).push({
        provider: p,
        presentation: {
          tone: isDefault ? "direct" : undefined,
          status: isDefault
            ? { label: t("providerCard.status.default"), dot: "direct" }
            : undefined,
          chips,
          buttons: [
            live
              ? {
                  key: "remove",
                  label: t("providerCard.action.remove"),
                  disabledReason: isDefault
                    ? t("copilot.defaultCannotRemove")
                    : undefined,
                  onClick: () => actions.remove(p),
                }
              : {
                  key: "add",
                  label: t("providerCard.action.add"),
                  onClick: () => actions.add(p),
                },
          ],
          deleteDisabledReason: isDefault
            ? t("copilot.defaultCannotRemove")
            : undefined,
        },
      });
      continue;
    }
    if (app === "kimi") {
      const official = isOfficialAccount(app, p);
      const live = input.isInConfig(p);
      // 官方卡可以编辑模型、可以移出 config.toml（登录留着，能再添加）；仍在 Kimi 里的
      // 官方卡不能直接删，删号在授权中心（连登录一起删）
      const deleteProtectedReason =
        official && live ? t("kimi.oauth.managedHint") : undefined;
      if (official) {
        chips.push({
          key: "official",
          label: t("providerCard.chip.official"),
          tone: "outline",
        });
      }
      const current = live && p.id === input.kimiCurrentId;
      // 「添加」只写进 config.toml（模型出现在 Kimi 的 /model 列表），「移除」从 config.toml
      // 拿掉、卡片留着；改 default_model 的「设为默认」和 OpenCode 一样收在「更多」菜单里
      const buttons: CardButton[] = [];
      const menuItems: CardMenuItem[] = [];
      if (!live) {
        buttons.push({
          key: "add",
          label: t("providerCard.action.add"),
          onClick: () => actions.add(p),
        });
      } else {
        if (!current) {
          menuItems.push({
            key: "setDefault",
            label: t("providerCard.action.setDefault"),
            onSelect: () => actions.setDefault(p),
          });
        }
        buttons.push({
          key: "remove",
          label: t("providerCard.action.remove"),
          disabledReason: current
            ? t("providerCard.reason.defaultCannotRemove")
            : undefined,
          onClick: () => actions.remove(p),
        });
      }
      (live ? added : available).push({
        provider: p,
        presentation: {
          tone: current ? "direct" : undefined,
          status: current
            ? { label: t("providerCard.status.default"), dot: "direct" }
            : undefined,
          chips,
          buttons,
          menuItems: menuItems.length ? menuItems : undefined,
          deleteDisabledReason:
            deleteProtectedReason ??
            (current ? t("providerCard.reason.inUseCannotDelete") : undefined),
        },
      });
      continue;
    }
    const isOmo = p.category === "omo";
    const isOmoSlim = p.category === "omo-slim";
    if (isOmo) chips.push({ key: "omo", label: "OMO", tone: "outline" });
    if (isOmoSlim) chips.push({ key: "slim", label: "Slim", tone: "outline" });

    // OMO / Slim：插件配置，同一时间只启用一个
    if (isOmo || isOmoSlim) {
      const enabled = isOmo
        ? p.id === input.currentOmoId
        : p.id === input.currentOmoSlimId;
      if (enabled) {
        // 分组标题已经写了「已添加」，按钮是「停用」，卡上不再重复写状态
        added.push({
          provider: p,
          presentation: {
            chips,
            buttons: [
              {
                key: "disable",
                label: t("providerCard.action.disable"),
                onClick: () => actions.disableOmo(p),
              },
            ],
          },
        });
      } else {
        available.push({
          provider: p,
          presentation: {
            chips,
            buttons: [
              {
                key: "enable",
                label: t("providerCard.action.enable"),
                onClick: () => actions.add(p),
              },
            ],
          },
        });
      }
      continue;
    }

    const managed = app === "hermes" && (input.isHermesManaged?.(p) ?? false);
    if (managed) {
      chips.push({
        key: "managed",
        label: t("providerCard.chip.hermesManaged"),
        tone: "outline",
        title: t("provider.managedByHermesHint"),
      });
    }
    const readOnlyReason = managed
      ? t("provider.managedByHermesHint")
      : undefined;

    if (!input.isInConfig(p)) {
      available.push({
        provider: p,
        presentation: {
          chips,
          dim: managed,
          editDisabledReason: readOnlyReason,
          deleteDisabledReason: readOnlyReason ?? piBlocked,
          buttons: [
            {
              key: "add",
              label: appHas(app, "piFamily")
                ? t("providerCard.action.enable")
                : t("providerCard.action.add"),
              onClick: () => actions.add(p),
              disabledReason: piBlocked,
            },
          ],
        },
      });
      continue;
    }

    // 已添加：白底、不写「● 已添加」（分组标题和「移除」已经说清楚）；蓝底只给默认那一家
    const buttons: CardButton[] = [];
    const menuItems: CardMenuItem[] = [];
    let status: CardPresentation["status"];
    let isDefault = false;
    let removeReason: string | undefined = piBlocked;

    // OpenCode 的顶层 model 一直允许移走所指的那家，这里不改；OpenClaw 不能
    if (app === "openclaw" || app === "opencode") {
      isDefault = input.defaultModel?.providerId === p.id;
      if (isDefault) {
        status = { label: t("providerCard.status.default"), dot: "direct" };
        chips.push({
          key: "defaultModel",
          label: t("providerCard.chip.defaultModel", {
            model: input.defaultModel?.model ?? "",
          }),
          tone: "outline",
        });
        if (app === "openclaw") {
          removeReason = t("providerCard.reason.defaultCannotRemove");
        }
      } else {
        const models = input.defaultModelOptions?.(p) ?? [];
        // 「设为默认」放「更多」菜单，不占卡片上的主操作位；多个模型时展开子菜单选。
        // OpenCode 内置供应商可以不列模型（运行时才有），给不出选项就不显示
        if (app === "openclaw" || models.length > 0) {
          menuItems.push({
            key: "setDefault",
            label: t("providerCard.action.setDefault"),
            onSelect: () => actions.setDefault(p, models[0]?.id),
            submenu:
              models.length > 1
                ? {
                    title: t("openclaw.selectDefaultModel"),
                    options: models.map((model) => ({
                      key: model.id,
                      label: model.name?.trim() || model.id,
                      detail:
                        model.name?.trim() && model.name.trim() !== model.id
                          ? model.id
                          : undefined,
                      onSelect: () => actions.setDefault(p, model.id),
                    })),
                  }
                : undefined,
          });
        }
      }
    }

    // Hermes 跟 OpenClaw / OpenCode 一样是累加式：model.provider 只是默认那家，
    // 「设为默认」收在「更多」菜单里，主操作位只留「移除」
    if (app === "hermes") {
      if (p.id === input.hermesCurrentId) {
        isDefault = true;
        status = { label: t("providerCard.status.default"), dot: "direct" };
        removeReason = t("providerCard.reason.defaultCannotRemove");
      } else {
        menuItems.push({
          key: "setDefault",
          label: t("providerCard.action.setDefault"),
          onSelect: () => actions.setDefault(p),
          disabledReason: readOnlyReason,
        });
      }
    }

    buttons.push({
      key: "remove",
      label: t("providerCard.action.remove"),
      onClick: () => actions.remove(p),
      disabledReason: removeReason ?? readOnlyReason,
    });

    added.push({
      provider: p,
      presentation: {
        tone: isDefault ? "direct" : undefined,
        status,
        chips,
        dim: managed,
        editDisabledReason: readOnlyReason,
        deleteDisabledReason: readOnlyReason ?? piBlocked,
        buttons,
        menuItems: menuItems.length ? menuItems : undefined,
      },
    });
  }

  return [
    {
      key: "added",
      title: t("providerCard.section.added", {
        count: official.length + added.length + (input.extraAdded ?? 0),
      }),
      help: {
        title: t("providerCard.section.addedHelpTitle"),
        // DSH 的供应商一起写进 Web 和 Desktop 两份配置，在这里说明
        body:
          app === "dsh"
            ? t("dsh.sharedProviders")
            : t("providerCard.section.addedHelp", {
                app: t(`apps.${app}`),
              }),
      },
      note: app === "dsh" ? t("dsh.sharedProvidersNote") : undefined,
      emptyText: t("providerCard.section.addedEmpty"),
      items: [...official, ...added],
    },
    {
      key: "available",
      title: t("providerCard.section.available", { count: available.length }),
      items: available,
    },
  ];
}
