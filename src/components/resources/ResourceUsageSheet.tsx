import { lazy, Suspense, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight } from "lucide-react";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { APP_PROFILE_SCOPE } from "@/components/profiles/scope";
import { useProfilesQuery } from "@/lib/query/profiles";
import type { Profile, ProfileScope } from "@/lib/api/profiles";
import type { AppId } from "@/lib/api/types";

const ProfileEditPanel = lazy(() =>
  import("@/components/profiles/ProfileEditPanel").then((module) => ({
    default: module.ProfileEditPanel,
  })),
);

interface Resource {
  kind: "skill" | "mcp" | "prompt";
  id: string;
  name: string;
}

interface Props {
  resource: Resource;
  apps: AppId[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
  busy?: boolean;
  /** Temporarily yield to a child dialog without losing the original trigger. */
  suspended?: boolean;
  children: ReactNode;
}

/** Global deployment and saved Profile references are independent relationships. */
export function ResourceUsageSheet({
  resource,
  apps,
  open,
  onOpenChange,
  busy = false,
  suspended = false,
  children,
}: Props) {
  const { t } = useTranslation();
  const opener = useRef<HTMLElement | null>(null);
  const [editing, setEditing] = useState<{
    profile: Profile;
    scope: ProfileScope;
  } | null>(null);

  return (
    <>
      <Sheet
        open={open && !editing && !suspended}
        onOpenChange={(next) => {
          if (!busy) onOpenChange(next);
        }}
      >
        <SheetContent
          width={440}
          className="motion-reduce:animate-none"
          closeLabel={t("common.close")}
          dismissOnOutsideClick={!busy}
          onOpenAutoFocus={() => {
            if (
              !opener.current &&
              document.activeElement instanceof HTMLElement
            )
              opener.current = document.activeElement;
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (!editing && !suspended) {
              opener.current?.focus();
              opener.current = null;
            }
          }}
        >
          <SheetHeader>
            <SheetTitle className="break-words">{resource.name}</SheetTitle>
            <SheetDescription>{t("resourceUsage.button")}</SheetDescription>
          </SheetHeader>
          <SheetBody className="space-y-6">
            <section
              className="space-y-3"
              aria-label={t("resourceUsage.globalTitle")}
            >
              <div className="space-y-1">
                <h3 className="text-sm font-medium">
                  {t("resourceUsage.globalTitle")}
                </h3>
                <p className="text-caption text-fg-2">
                  {t("resourceUsage.globalHint")}
                </p>
              </div>
              {apps.length ? (
                children
              ) : (
                <p className="text-sm text-fg-2">
                  {t("resourceUsage.noTargets")}
                </p>
              )}
            </section>
            <ProfileReferences
              resource={resource}
              apps={apps}
              disabled={busy}
              onEdit={(profile, scope) => setEditing({ profile, scope })}
            />
          </SheetBody>
        </SheetContent>
      </Sheet>
      {open && editing && (
        <Suspense fallback={<p role="status">{t("common.loading")}</p>}>
          <ProfileEditPanel
            profile={editing.profile}
            scope={editing.scope}
            initialTab={
              resource.kind === "prompt" ? "instructions" : "resources"
            }
            onClose={() => setEditing(null)}
          />
        </Suspense>
      )}
    </>
  );
}

function ProfileReferences({
  resource,
  apps,
  disabled,
  onEdit,
}: {
  resource: Resource;
  apps: AppId[];
  disabled: boolean;
  onEdit: (profile: Profile, scope: ProfileScope) => void;
}) {
  const { t } = useTranslation();
  const { data, isPending, isError, refetch } = useProfilesQuery();
  const references = apps.flatMap((app) => {
    const scope = APP_PROFILE_SCOPE[app];
    if (!scope) return [];
    return (data?.profiles ?? []).flatMap((profile) => {
      const payload = profile.payload;
      const referenced =
        resource.kind === "prompt"
          ? payload.prompts[scope] === resource.id
          : (resource.kind === "skill"
              ? payload.skills[scope]
              : payload.mcp[scope]
            )?.includes(resource.id);
      return referenced ? [{ app, scope, profile }] : [];
    });
  });

  return (
    <section className="space-y-3" aria-label={t("resourceUsage.profileTitle")}>
      <div className="space-y-1">
        <h3 className="text-sm font-medium">
          {t("resourceUsage.profileTitle")}
        </h3>
        <p className="text-caption text-fg-2">
          {t("resourceUsage.profileHint")}
        </p>
      </div>
      {isPending ? (
        <p role="status" className="text-sm text-fg-2">
          {t("common.loading")}
        </p>
      ) : isError ? (
        <div role="alert" className="space-y-2 text-sm text-danger-text">
          <p>{t("resourceUsage.referencesFailed")}</p>
          <Button variant="outline" size="sm" onClick={() => void refetch()}>
            {t("common.retry")}
          </Button>
        </div>
      ) : references.length ? (
        <ul className="divide-y divide-border rounded-panel border border-border">
          {references.map(({ app, scope, profile }) => (
            <li key={scope + ":" + profile.id}>
              <button
                type="button"
                disabled={disabled}
                onClick={() => onEdit(profile, scope)}
                className="flex min-h-14 w-full items-center gap-3 rounded-control px-3 py-2 text-start transition-colors hover:bg-subtle focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-50"
              >
                <AppGlyph app={app} size={18} />
                <span className="min-w-0 flex-1">
                  <span className="block text-caption text-fg-2">
                    {APP_DISPLAY_NAME[app]} ·{" "}
                    {t(
                      profile.target === "global"
                        ? "resourceUsage.globalProfile"
                        : "resourceUsage.projectProfile",
                    )}
                  </span>
                  <span className="block break-words text-sm font-medium">
                    {profile.name}
                  </span>
                </span>
                <ChevronRight
                  className="h-4 w-4 shrink-0 text-fg-3"
                  aria-hidden="true"
                />
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-fg-2">{t("resourceUsage.noReferences")}</p>
      )}
    </section>
  );
}

export function ResourceGlobalToggle({
  app,
  enabled,
  onToggle,
  onRetry,
  disabled,
  error,
  note,
}: {
  app: AppId;
  enabled: boolean;
  onToggle: (enabled: boolean) => void;
  onRetry?: () => void;
  disabled?: boolean;
  error?: string;
  note?: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <div className="rounded-panel border border-border px-3 py-2">
      <label className="flex min-h-9 cursor-pointer items-center gap-3">
        <AppGlyph app={app} size={18} />
        <span className="min-w-0 flex-1 text-sm font-medium">
          {APP_DISPLAY_NAME[app]}
        </span>
        <Switch
          checked={enabled}
          disabled={disabled}
          onCheckedChange={onToggle}
          aria-label={t("resourceUsage.globalToggle", {
            app: APP_DISPLAY_NAME[app],
          })}
        />
      </label>
      {note && <div className="mt-1 text-caption text-fg-2">{note}</div>}
      {error && (
        <p
          role="alert"
          className="mt-1 break-words text-caption text-danger-text"
        >
          {error}
        </p>
      )}
      {error && onRetry && (
        <Button
          variant="outline"
          size="sm"
          disabled={disabled}
          onClick={onRetry}
          className="mt-2"
        >
          {t("common.retry")}
        </Button>
      )}
    </div>
  );
}
