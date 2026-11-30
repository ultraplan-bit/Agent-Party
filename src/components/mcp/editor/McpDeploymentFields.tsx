import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { Notice } from "@/components/ui/notice";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { cn } from "@/lib/utils";
import {
  CHECKBOX_CLASS,
  DisclosureButton,
  FIELD_CLASS,
  LABEL_CLASS,
} from "../formBits";
import { type AppIdWith } from "@/config/appSpecs";
import type { McpEditor } from "./useMcpEditor";
export function McpDeploymentFields({
  editor,
  visibleAppIds,
}: {
  editor: Pick<
    McpEditor,
    | "apps"
    | "setApps"
    | "meta"
    | "setMeta"
    | "metaOpen"
    | "setMetaOpen"
    | "batch"
    | "sseAsHttpApps"
    | "sseRejectedApps"
    | "appNames"
  >;
  visibleAppIds: AppIdWith<"mcp">[];
}) {
  const { t } = useTranslation();
  const {
    apps,
    setApps,
    meta,
    setMeta,
    metaOpen,
    setMetaOpen,
    batch,
    sseAsHttpApps,
    sseRejectedApps,
    appNames,
  } = editor;
  return (
    <>
      <div
        role="group"
        aria-labelledby="mcp-apps-label"
        className="flex min-w-0 flex-col gap-2"
      >
        <div className="flex items-center gap-0.5">
          <span id="mcp-apps-label" className={LABEL_CLASS}>
            {t("mcpPage.drawer.writeTo")}
          </span>
          <HelpTip title={t("mcpPage.drawer.writeToHelpTitle")}>
            {t("mcpPage.drawer.writeToHelp")}
          </HelpTip>
        </div>
        <div className="grid grid-cols-2 gap-x-4 gap-y-2">
          {visibleAppIds.map((app) => (
            <label
              key={app}
              className="flex h-6 cursor-pointer items-center gap-2 text-body"
            >
              <input
                type="checkbox"
                className={CHECKBOX_CLASS}
                checked={apps[app]}
                onChange={(event) =>
                  setApps((prev) => ({
                    ...prev,
                    [app]: event.target.checked,
                  }))
                }
              />
              <AppGlyph app={app} size={16} badgeClassName="bg-surface" />
              <span className="whitespace-nowrap">{APP_DISPLAY_NAME[app]}</span>
            </label>
          ))}
        </div>
        {sseAsHttpApps.length > 0 && (
          <Notice
            tone="warning"
            title={t("mcpPage.drawer.sseAsHttpTitle", {
              apps: appNames(sseAsHttpApps),
            })}
          >
            {t("mcpPage.drawer.sseAsHttpBody", {
              apps: appNames(sseAsHttpApps),
            })}
          </Notice>
        )}
        {sseRejectedApps.length > 0 && (
          <Notice
            tone="warning"
            title={t("mcpPage.drawer.sseRejectedTitle", {
              apps: appNames(sseRejectedApps),
            })}
          >
            {t("mcpPage.drawer.sseRejectedBody")}
          </Notice>
        )}
      </div>

      {!batch && (
        <div className="flex flex-col gap-3">
          <DisclosureButton
            open={metaOpen}
            controls="mcp-meta"
            onToggle={() => setMetaOpen((value) => !value)}
            hint={t("mcpPage.drawer.metaHint")}
          >
            {t("mcpPage.drawer.meta")}
          </DisclosureButton>
          {metaOpen && (
            <div id="mcp-meta" className="flex flex-col gap-3.5">
              <div className="flex flex-col gap-1.5">
                <div className="flex items-center gap-0.5">
                  <label htmlFor="mcp-meta-name" className={LABEL_CLASS}>
                    {t("mcpPage.drawer.displayName")}
                  </label>
                  <HelpTip title={t("mcpPage.drawer.displayNameHelpTitle")}>
                    {t("mcpPage.drawer.displayNameHelp")}
                  </HelpTip>
                </div>
                <input
                  id="mcp-meta-name"
                  type="text"
                  className={FIELD_CLASS}
                  value={meta.name}
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) =>
                    setMeta((prev) => ({
                      ...prev,
                      name: event.target.value,
                    }))
                  }
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-meta-desc" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.description")}
                </label>
                <textarea
                  id="mcp-meta-desc"
                  rows={2}
                  className={cn(FIELD_CLASS, "h-auto py-2")}
                  value={meta.description}
                  onChange={(event) =>
                    setMeta((prev) => ({
                      ...prev,
                      description: event.target.value,
                    }))
                  }
                  autoCorrect="off"
                  autoCapitalize="off"
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-meta-tags" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.tags")}
                </label>
                <input
                  id="mcp-meta-tags"
                  type="text"
                  className={FIELD_CLASS}
                  value={meta.tags}
                  placeholder={t("mcpPage.drawer.tagsPlaceholder")}
                  autoComplete="off"
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) =>
                    setMeta((prev) => ({
                      ...prev,
                      tags: event.target.value,
                    }))
                  }
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-meta-home" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.homepage")}
                </label>
                <input
                  id="mcp-meta-home"
                  type="text"
                  inputMode="url"
                  className={FIELD_CLASS}
                  value={meta.homepage}
                  placeholder="https://"
                  autoComplete="off"
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) =>
                    setMeta((prev) => ({
                      ...prev,
                      homepage: event.target.value,
                    }))
                  }
                />
              </div>
              <div className="flex flex-col gap-1.5">
                <label htmlFor="mcp-meta-docs" className={LABEL_CLASS}>
                  {t("mcpPage.drawer.docs")}
                </label>
                <input
                  id="mcp-meta-docs"
                  type="text"
                  inputMode="url"
                  className={FIELD_CLASS}
                  value={meta.docs}
                  placeholder="https://"
                  autoComplete="off"
                  spellCheck={false}
                  autoCorrect="off"
                  autoCapitalize="off"
                  onChange={(event) =>
                    setMeta((prev) => ({
                      ...prev,
                      docs: event.target.value,
                    }))
                  }
                />
              </div>
            </div>
          )}
        </div>
      )}
    </>
  );
}
