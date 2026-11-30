import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  yamlNodeFromText,
  yamlNodeToText,
  type YamlNodeError,
} from "../helpers/yamlNode";
import { OMP_SECTION, parseJsonObject } from "./piFormData";
export function useOmpConfigText(
  isOmp: boolean,
  providerKey: string,
  settingsConfigText: string,
  handleSettingsConfigChange: (text: string) => void,
) {
  const { t } = useTranslation();
  const ompKey = providerKey.trim() || "custom";
  const [ompText, setOmpText] = useState("");
  const [ompError, setOmpError] = useState<YamlNodeError | null>(null);
  const ompEmittedRef = useRef<{ json: string; key: string } | null>(null);
  useEffect(() => {
    if (!isOmp) return;
    const emitted = ompEmittedRef.current;
    if (emitted?.json === settingsConfigText && emitted.key === ompKey) return;
    const config = parseJsonObject(settingsConfigText);
    if (!config) return;
    ompEmittedRef.current = { json: settingsConfigText, key: ompKey };
    setOmpText(yamlNodeToText(OMP_SECTION, ompKey, config));
    setOmpError(null);
  }, [isOmp, ompKey, settingsConfigText]);
  const ompErrorMessage = !ompError
    ? null
    : ompError.kind === "syntax"
      ? t("providerForm.nativeConfig.invalid", {
          format: "YAML",
          error: ompError.detail,
        })
      : t("providerForm.nativeConfig.scope", {
          section: `${OMP_SECTION}.${ompKey}`,
        });
  const handleOmpTextChange = (text: string) => {
    setOmpText(text);
    const parsed = yamlNodeFromText(text, OMP_SECTION, ompKey);
    if (!parsed.ok) {
      setOmpError(parsed.error);
      return;
    }
    setOmpError(null);
    const json = JSON.stringify(parsed.value, null, 2);
    ompEmittedRef.current = { json, key: ompKey };
    handleSettingsConfigChange(json);
  };

  return { ompText, ompError, ompErrorMessage, handleOmpTextChange };
}
