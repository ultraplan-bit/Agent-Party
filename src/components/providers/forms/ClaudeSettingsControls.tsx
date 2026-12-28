import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";

type SettingsScope = "global" | "project" | "provider";
type Values = Record<string, unknown>;

interface ClaudeSettingsControlsProps {
  scope: SettingsScope;
  value: Values;
  onChange: (next: Values) => void;
  disabled?: boolean;
}

const BOOLEAN_SETTINGS = [
  "includeGitInstructions",
  "alwaysThinkingEnabled",
  "fastMode",
  "autoMemoryEnabled",
  "autoCompactEnabled",
] as const;

function updateSetting(value: Values, key: string, nextValue: unknown): Values {
  const next = { ...value };
  if (key === "DISABLE_AUTOUPDATER") {
    const env = { ...((value.env as Values | undefined) ?? {}) };
    if (nextValue === undefined) delete env.DISABLE_AUTOUPDATER;
    else env.DISABLE_AUTOUPDATER = nextValue;
    if (Object.keys(env).length === 0) delete next.env;
    else next.env = env;
  } else if (nextValue === undefined) {
    delete next[key];
  } else {
    next[key] = nextValue;
  }
  return next;
}

function settingValue(value: Values, key: string) {
  if (key === "DISABLE_AUTOUPDATER") {
    return (value.env as Values | undefined)?.DISABLE_AUTOUPDATER;
  }
  return value[key];
}

function Choice({
  scope,
  value,
  onChange,
  setting,
  label,
  help,
  options,
  disabled,
}: {
  scope: SettingsScope;
  value: Values;
  onChange: (next: Values) => void;
  setting: string;
  label: string;
  help: string;
  options: Array<{ value: string; label: string }>;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const current = settingValue(value, setting);
  const selected = current === undefined ? "inherit" : String(current);
  const id = `claude-${scope}-setting-${setting.toLowerCase()}`;
  return (
    <div className="flex min-w-0 flex-col gap-1.5 text-sm text-fg-2">
      <div className="flex items-center gap-1.5">
        <label htmlFor={id}>{label}</label>
        <HelpTip title={label}>{help}</HelpTip>
      </div>
      <select
        id={id}
        className="h-9 rounded-md border border-border bg-bg px-2 text-fg-1"
        value={selected}
        disabled={disabled}
        onChange={(event) => {
          const raw = event.target.value;
          let next: unknown;
          if (raw === "inherit") next = undefined;
          else if (raw === "true") next = true;
          else if (raw === "false") next = false;
          else next = raw;
          onChange(updateSetting(value, setting, next));
        }}
      >
        <option value="inherit">
          {scope === "global"
            ? t("claudeSettings.useDefault", {
                defaultValue: "Use Claude Code default",
              })
            : t("claudeSettings.inherit", { defaultValue: "Inherit" })}
        </option>
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    </div>
  );
}

export function ClaudeSettingsControls({
  scope,
  value,
  onChange,
  disabled = false,
}: ClaudeSettingsControlsProps) {
  const { t } = useTranslation();
  const attribution = value.attribution;
  const hidesAttribution =
    attribution === false ||
    (typeof attribution === "object" &&
      attribution !== null &&
      (attribution as Values).commit === "" &&
      (attribution as Values).pr === "" &&
      (attribution as Values).sessionUrl === false);
  const attributionLabel = t("claudeSettings.attribution", {
    defaultValue: "署名与会话链接",
  });
  const attributionHelp = t("claudeSettings.attributionHelp");

  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <div className="flex min-w-0 flex-col gap-1.5 text-sm text-fg-2">
        <div className="flex items-center gap-1.5">
          <label htmlFor={`claude-${scope}-setting-attribution`}>
            {attributionLabel}
          </label>
          <HelpTip title={attributionLabel}>{attributionHelp}</HelpTip>
        </div>
        <select
          id={`claude-${scope}-setting-attribution`}
          className="h-9 rounded-md border border-border bg-bg px-2 text-fg-1"
          disabled={disabled}
          value={
            attribution === undefined
              ? "inherit"
              : hidesAttribution
                ? "hide"
                : "show"
          }
          onChange={(event) => {
            const next =
              event.target.value === "hide"
                ? { commit: "", pr: "", sessionUrl: false }
                : event.target.value === "show"
                  ? scope === "global"
                    ? undefined
                    : {}
                  : undefined;
            onChange(updateSetting(value, "attribution", next));
          }}
        >
          <option value="inherit">
            {scope === "global"
              ? t("claudeSettings.useDefault", {
                  defaultValue: "Use Claude Code default",
                })
              : t("claudeSettings.inherit", { defaultValue: "Inherit" })}
          </option>
          <option value="hide">
            {t("claudeSettings.hideAttribution", {
              defaultValue: "Hide attribution and session links",
            })}
          </option>
          <option value="show">
            {t("claudeSettings.showAttribution", {
              defaultValue: "Show attribution and session links",
            })}
          </option>
        </select>
      </div>
      {BOOLEAN_SETTINGS.map((key) => (
        <Choice
          key={key}
          scope={scope}
          value={value}
          onChange={onChange}
          disabled={disabled}
          setting={key}
          label={t(`claudeSettings.${key}`, { defaultValue: key })}
          help={t(`claudeSettings.${key}Help`)}
          options={[
            {
              value: "true",
              label: t("claudeSettings.enabled", { defaultValue: "Enabled" }),
            },
            {
              value: "false",
              label: t("claudeSettings.disabled", { defaultValue: "Disabled" }),
            },
          ]}
        />
      ))}
      {scope !== "project" && (
        <>
          <Choice
            scope={scope}
            value={value}
            onChange={onChange}
            disabled={disabled}
            setting="DISABLE_AUTOUPDATER"
            label={t("claudeSettings.disableAutoUpgrade", {
              defaultValue: "Disable background auto-updates",
            })}
            help={t("claudeSettings.disableAutoUpgradeHelp")}
            options={[
              {
                value: "1",
                label: t("claudeSettings.enabled", {
                  defaultValue: "Enabled",
                }),
              },
              {
                value: "0",
                label: t("claudeSettings.disabled", {
                  defaultValue: "Disabled",
                }),
              },
            ]}
          />
          <Choice
            scope={scope}
            value={value}
            onChange={onChange}
            disabled={disabled}
            setting="autoUpdatesChannel"
            label={t("claudeSettings.autoUpdatesChannel", {
              defaultValue: "Update channel",
            })}
            help={t("claudeSettings.autoUpdatesChannelHelp")}
            options={[
              { value: "latest", label: "latest" },
              { value: "stable", label: "stable" },
            ]}
          />
        </>
      )}
      <Choice
        scope={scope}
        value={value}
        onChange={onChange}
        disabled={disabled}
        setting="effortLevel"
        label={t("claudeSettings.effortLevel", { defaultValue: "推理强度" })}
        help={t("claudeSettings.effortLevelHelp")}
        options={[
          { value: "low", label: "low" },
          { value: "medium", label: "medium" },
          { value: "high", label: "high" },
          { value: "xhigh", label: "xhigh" },
        ]}
      />
      <Choice
        scope={scope}
        value={value}
        onChange={onChange}
        disabled={disabled}
        setting="outputStyle"
        label={t("claudeSettings.outputStyle", { defaultValue: "输出风格" })}
        help={t("claudeSettings.outputStyleHelp")}
        options={[
          { value: "default", label: "default" },
          { value: "explanatory", label: "explanatory" },
          { value: "learning", label: "learning" },
        ]}
      />
      <div className="flex min-w-0 flex-col gap-1.5 text-sm text-fg-2">
        <div className="flex items-center gap-1.5">
          <label htmlFor={`claude-${scope}-setting-language`}>
            {t("claudeSettings.language", {
              defaultValue: "Response language",
            })}
          </label>
          <HelpTip title={t("claudeSettings.language")}>
            {t("claudeSettings.languageHelp")}
          </HelpTip>
        </div>
        <input
          id={`claude-${scope}-setting-language`}
          className="h-9 rounded-md border border-border bg-bg px-2 text-fg-1"
          disabled={disabled}
          value={typeof value.language === "string" ? value.language : ""}
          placeholder={
            scope === "global"
              ? t("claudeSettings.useDefault", {
                  defaultValue: "Use Claude Code default",
                })
              : t("claudeSettings.inherit", { defaultValue: "Inherit" })
          }
          onChange={(event) =>
            onChange(
              updateSetting(value, "language", event.target.value || undefined),
            )
          }
        />
      </div>
      <div className="flex min-w-0 flex-col gap-1.5 text-sm text-fg-2">
        <div className="flex items-center gap-1.5">
          <label htmlFor={`claude-${scope}-setting-autocompactwindow`}>
            {t("claudeSettings.autoCompactWindow", {
              defaultValue: "Auto-compact context window",
            })}
          </label>
          <HelpTip title={t("claudeSettings.autoCompactWindow")}>
            {t("claudeSettings.autoCompactWindowHelp")}
          </HelpTip>
        </div>
        <input
          id={`claude-${scope}-setting-autocompactwindow`}
          type="number"
          min={1}
          className="h-9 rounded-md border border-border bg-bg px-2 text-fg-1"
          disabled={disabled}
          value={
            typeof value.autoCompactWindow === "number"
              ? value.autoCompactWindow
              : ""
          }
          placeholder={
            scope === "global"
              ? t("claudeSettings.useDefault", {
                  defaultValue: "Use Claude Code default",
                })
              : t("claudeSettings.inherit", { defaultValue: "Inherit" })
          }
          onChange={(event) => {
            const parsed = Number(event.target.value);
            onChange(
              updateSetting(
                value,
                "autoCompactWindow",
                Number.isFinite(parsed) && parsed > 0 ? parsed : undefined,
              ),
            );
          }}
        />
      </div>
    </div>
  );
}
