import type { TFunction } from "i18next";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { isOfficialAccount } from "@/utils/providerCapabilities";

export {
  blockedFromRouting,
  buildSwitchSections,
  queueMoveSortUpdates,
  type SwitchModeInput,
} from "./presentation/switchSections";
export { buildAdditiveSections } from "./presentation/additiveSections";

/**
 * 供应商卡片怎么画（v7）：当前那张的模式色、状态文字或按钮、徽标。由列表按应用和正在查看的
 * 模式算好交给卡片，卡片本身不再判断模式。
 */
export type CardTone = "direct" | "route" | "stack";

export type ChipTone =
  | "outline"
  | "direct"
  | "route"
  | "stack"
  | "success"
  | "warning"
  | "danger";

export interface CardChip {
  key: string;
  label: string;
  tone: ChipTone;
  title?: string;
}

export interface CardMenuOption {
  key: string;
  label: string;
  detail?: string;
  onSelect: () => void;
}

/** 「更多」菜单里跟当前模式有关的一项。 */
export interface CardMenuItem {
  key: string;
  label: string;
  /** 不能点的原因：照常列出来，原因写在名字下面 */
  disabledReason?: string;
  onSelect: () => void;
  /** 展开成子菜单选一项（OpenClaw / OpenCode 的「设为默认」选默认模型） */
  submenu?: { title: string; options: CardMenuOption[] };
}

export interface CardButton {
  key: string;
  label: string;
  onClick: () => void;
  /** 不能点的原因：按钮照常画出来，原因挂在按钮的说明卡上 */
  disabledReason?: string;
}

export interface CardPresentation {
  /** 当前那张：模式色边框 + 淡底；共存式应用的默认那家（OpenClaw / OpenCode / Kimi 默认、Hermes 当前）也用 direct */
  tone?: CardTone;
  /** 主操作位换成状态文字（使用中 / 路由中 / 当前默认 / 已添加…） */
  status?: { label: string; dot: CardTone | "muted" };
  buttons: CardButton[];
  /** 「更多」菜单最前面、跟当前模式有关的操作（聚合页、OpenClaw / OpenCode 的「设为默认」） */
  menuItems?: CardMenuItem[];
  chips: CardChip[];
  /** 整卡淡一些（不能用于当前模式的官方订阅、Hermes 托管） */
  dim?: boolean;
  /** 故障转移队列里的上移 / 下移（键盘也能排序） */
  move?: { onUp?: () => void; onDown?: () => void };
  /** 在队列里且路由服务在跑时显示健康状态 */
  showHealth?: boolean;
  /** 编辑 / 删除不可用的原因（当前那家不能删、Hermes 托管只能在 Web UI 改…） */
  editDisabledReason?: string;
  deleteDisabledReason?: string;
}

export interface ProviderSection {
  key: string;
  title?: string;
  help?: { title: string; body: string };
  /** 标题后面一句常驻的灰字说明（DSH：Web 和 Desktop 共用这份列表） */
  note?: string;
  emptyText?: string;
  items: { provider: Provider; presentation: CardPresentation }[];
}

// ─── 启动器式应用（Antigravity）──────────────────────────────────────────────

export interface LaunchInput {
  app: AppId;
  t: TFunction;
  providers: Provider[];
  openTerminal: (provider: Provider) => void;
}

/**
 * Antigravity：第三方 Key 只能经环境变量交给 Agent Party 打开的那个 agy，管不到用户自己敲的
 * `agy`，所以没有「启用 / 使用中」，每张卡的主操作就是「打开终端」，哪张都能删。
 */
export function buildLaunchSections(input: LaunchInput): ProviderSection[] {
  const { app, t, providers, openTerminal } = input;
  return [
    {
      key: "all",
      items: providers.map((p) => ({
        provider: p,
        presentation: {
          chips: isOfficialAccount(app, p)
            ? [
                {
                  key: "official",
                  label: t("providerCard.chip.official"),
                  tone: "outline",
                },
              ]
            : [],
          buttons: [
            {
              key: "openTerminal",
              label: t("provider.openTerminalWithProvider"),
              onClick: () => openTerminal(p),
            },
          ],
        },
      })),
    },
  ];
}
