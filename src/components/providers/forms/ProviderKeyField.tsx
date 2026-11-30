import { useTranslation } from "react-i18next";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { type AppId } from "@/lib/api";
import { isHermesBuiltinProviderId } from "@/config/hermesBuiltinProviderIds";
import { Label } from "@/components/ui/label";
import {
  useOpencodeFormState,
  useOpenclawFormState,
  useHermesFormState,
} from "./hooks";

import { normalizeProviderKey } from "./helpers/providerFormNormalization";

interface Props {
  appId: AppId;
  isAnyOmoCategory: boolean;
  opencodeForm: Pick<
    ReturnType<typeof useOpencodeFormState>,
    "opencodeProviderKey" | "setOpencodeProviderKey"
  >;
  openclawForm: Pick<
    ReturnType<typeof useOpenclawFormState>,
    "openclawProviderKey" | "setOpenclawProviderKey"
  >;
  hermesForm: Pick<
    ReturnType<typeof useHermesFormState>,
    "hermesProviderKey" | "setHermesProviderKey"
  >;
  isProviderKeyLocked: boolean;
  isProviderKeyLockStateLoading: boolean;
  additiveExistingProviderKeys: string[];
  isOpencodeProviderKeyInvalid: boolean;
}
export function ProviderKeyField({
  appId,
  isAnyOmoCategory,
  opencodeForm,
  openclawForm,
  hermesForm,
  isProviderKeyLocked,
  isProviderKeyLockStateLoading,
  additiveExistingProviderKeys,
  isOpencodeProviderKeyInvalid,
}: Props) {
  const { t } = useTranslation();
  return appId === "opencode" && !isAnyOmoCategory ? (
    <div className="space-y-2">
      <Label htmlFor="opencode-key">
        {t("opencode.providerKey")}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <ImeSafeInput
        id="opencode-key"
        value={opencodeForm.opencodeProviderKey}
        onValueChange={opencodeForm.setOpencodeProviderKey}
        normalize={normalizeProviderKey}
        placeholder={t("opencode.providerKeyPlaceholder")}
        disabled={isProviderKeyLocked || isProviderKeyLockStateLoading}
        className={
          (additiveExistingProviderKeys.includes(
            opencodeForm.opencodeProviderKey,
          ) &&
            !isProviderKeyLocked) ||
          isOpencodeProviderKeyInvalid
            ? "border-destructive"
            : ""
        }
      />
      {additiveExistingProviderKeys.includes(
        opencodeForm.opencodeProviderKey,
      ) &&
        !isProviderKeyLocked && (
          <p className="text-xs text-destructive">
            {t("opencode.providerKeyDuplicate")}
          </p>
        )}
      {isOpencodeProviderKeyInvalid && (
        <p className="text-xs text-destructive">
          {t("opencode.providerKeyInvalid")}
        </p>
      )}
      {!(
        additiveExistingProviderKeys.includes(
          opencodeForm.opencodeProviderKey,
        ) && !isProviderKeyLocked
      ) &&
        !isOpencodeProviderKeyInvalid && (
          <p className="text-xs text-fg-2">
            {isProviderKeyLocked
              ? t("opencode.providerKeyLockedHint", {
                  defaultValue:
                    "该供应商已添加到应用配置中，供应商标识不可修改",
                })
              : t("opencode.providerKeyHint")}
          </p>
        )}
    </div>
  ) : appId === "openclaw" ? (
    <div className="space-y-2">
      <Label htmlFor="openclaw-key">
        {t("openclaw.providerKey")}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <ImeSafeInput
        id="openclaw-key"
        value={openclawForm.openclawProviderKey}
        onValueChange={openclawForm.setOpenclawProviderKey}
        normalize={normalizeProviderKey}
        placeholder={t("openclaw.providerKeyPlaceholder")}
        disabled={isProviderKeyLocked || isProviderKeyLockStateLoading}
        className={
          (additiveExistingProviderKeys.includes(
            openclawForm.openclawProviderKey,
          ) &&
            !isProviderKeyLocked) ||
          (openclawForm.openclawProviderKey.trim() !== "" &&
            !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(openclawForm.openclawProviderKey))
            ? "border-destructive"
            : ""
        }
      />
      {additiveExistingProviderKeys.includes(
        openclawForm.openclawProviderKey,
      ) &&
        !isProviderKeyLocked && (
          <p className="text-xs text-destructive">
            {t("openclaw.providerKeyDuplicate")}
          </p>
        )}
      {openclawForm.openclawProviderKey.trim() !== "" &&
        !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(openclawForm.openclawProviderKey) && (
          <p className="text-xs text-destructive">
            {t("openclaw.providerKeyInvalid")}
          </p>
        )}
      {!(
        additiveExistingProviderKeys.includes(
          openclawForm.openclawProviderKey,
        ) && !isProviderKeyLocked
      ) &&
        (openclawForm.openclawProviderKey.trim() === "" ||
          /^[a-z0-9]+(-[a-z0-9]+)*$/.test(
            openclawForm.openclawProviderKey,
          )) && (
          <p className="text-xs text-fg-2">
            {isProviderKeyLocked
              ? t("openclaw.providerKeyLockedHint", {
                  defaultValue:
                    "该供应商已添加到应用配置中，供应商标识不可修改",
                })
              : t("openclaw.providerKeyHint")}
          </p>
        )}
    </div>
  ) : appId === "hermes" ? (
    <div className="space-y-2">
      <Label htmlFor="hermes-key">
        {t("hermes.form.providerKey", {
          defaultValue: "Provider Key",
        })}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <ImeSafeInput
        id="hermes-key"
        value={hermesForm.hermesProviderKey}
        onValueChange={hermesForm.setHermesProviderKey}
        normalize={normalizeProviderKey}
        placeholder={t("hermes.form.providerKeyPlaceholder", {
          defaultValue: "my-provider",
        })}
        disabled={isProviderKeyLocked || isProviderKeyLockStateLoading}
        className={
          (additiveExistingProviderKeys.includes(
            hermesForm.hermesProviderKey,
          ) &&
            !isProviderKeyLocked) ||
          (hermesForm.hermesProviderKey.trim() !== "" &&
            !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(hermesForm.hermesProviderKey))
            ? "border-destructive"
            : ""
        }
      />
      {additiveExistingProviderKeys.includes(hermesForm.hermesProviderKey) &&
        !isProviderKeyLocked && (
          <p className="text-xs text-destructive">
            {t("hermes.form.providerKeyDuplicate")}
          </p>
        )}
      {hermesForm.hermesProviderKey.trim() !== "" &&
        !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(hermesForm.hermesProviderKey) && (
          <p className="text-xs text-destructive">
            {t("hermes.form.providerKeyInvalid")}
          </p>
        )}
      {isHermesBuiltinProviderId(hermesForm.hermesProviderKey) && (
        <p
          className="text-xs text-warning-text"
          data-testid="hermes-key-builtin-warning"
        >
          {t(
            isProviderKeyLocked
              ? "hermes.form.providerKeyBuiltinLocked"
              : "hermes.form.providerKeyBuiltin",
            { key: hermesForm.hermesProviderKey.trim() },
          )}
        </p>
      )}
      {!isHermesBuiltinProviderId(hermesForm.hermesProviderKey) &&
        !(
          additiveExistingProviderKeys.includes(hermesForm.hermesProviderKey) &&
          !isProviderKeyLocked
        ) &&
        (hermesForm.hermesProviderKey.trim() === "" ||
          /^[a-z0-9]+(-[a-z0-9]+)*$/.test(hermesForm.hermesProviderKey)) && (
          <p className="text-xs text-fg-2">
            {isProviderKeyLocked
              ? t("hermes.form.providerKeyLockedHint", {
                  defaultValue:
                    "This provider is in Hermes config; key is locked.",
                })
              : t("hermes.form.providerKeyHint", {
                  defaultValue:
                    "Lowercase letters, numbers, and hyphens only. Used as the provider name in config.yaml.",
                })}
          </p>
        )}
    </div>
  ) : null;
}
