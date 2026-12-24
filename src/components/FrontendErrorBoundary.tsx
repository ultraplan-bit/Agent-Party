import React from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, RefreshCw, TriangleAlert, X } from "lucide-react";
import i18n from "@/i18n";
import { reportFrontendError } from "@/lib/frontendLogger";
import {
  DRAG_REGION_ATTR,
  DRAG_REGION_STYLE,
  isLinux,
  isWindows,
} from "@/lib/platform";
import { Button } from "@/components/ui/button";

interface FrontendErrorBoundaryState {
  hasError: boolean;
  showWindowControls: boolean;
}

export class FrontendErrorBoundary extends React.Component<
  React.PropsWithChildren,
  FrontendErrorBoundaryState
> {
  state: FrontendErrorBoundaryState = {
    hasError: false,
    showWindowControls:
      isWindows() ||
      (isLinux() &&
        typeof document !== "undefined" &&
        document.body?.dataset?.appWindowControls === "true"),
  };

  static getDerivedStateFromError(): Partial<FrontendErrorBoundaryState> {
    return {
      hasError: true,
      showWindowControls:
        isWindows() ||
        (isLinux() &&
          typeof document !== "undefined" &&
          document.body?.dataset?.appWindowControls === "true"),
    };
  }

  componentDidCatch(error: Error, info: React.ErrorInfo): void {
    reportFrontendError(
      "react.error_boundary",
      error,
      info.componentStack ?? undefined,
    );
    if (isLinux()) {
      void getCurrentWindow()
        .isDecorated()
        .then((decorated) => {
          if (!decorated && !this.state.showWindowControls) {
            this.setState({ showWindowControls: true });
          }
        })
        .catch(() => {});
    }
  }

  render(): React.ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    const { showWindowControls } = this.state;

    return (
      <main className="relative flex min-h-screen items-center justify-center bg-surface p-6 text-fg-1">
        <div
          {...(showWindowControls
            ? { "data-tauri-drag-region": true }
            : DRAG_REGION_ATTR)}
          style={DRAG_REGION_STYLE as React.CSSProperties}
          className="fixed inset-x-0 top-0 flex h-[52px] items-center justify-end gap-1 px-4"
        >
          {showWindowControls && (
            <>
              <button
                type="button"
                aria-label={i18n.t("header.windowMinimize", {
                  defaultValue: "最小化",
                })}
                onClick={() =>
                  void getCurrentWindow()
                    .minimize()
                    .catch(() => {})
                }
                className="flex h-7 w-7 items-center justify-center rounded-control text-fg-2 hover:bg-subtle hover:text-fg-1"
              >
                <Minus className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                aria-label={i18n.t("header.windowClose", {
                  defaultValue: "关闭",
                })}
                onClick={() =>
                  void getCurrentWindow()
                    .close()
                    .catch(() => {})
                }
                className="flex h-7 w-7 items-center justify-center rounded-control text-fg-2 hover:bg-danger hover:text-white"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </>
          )}
        </div>
        <section
          role="alert"
          className="w-full max-w-md space-y-5 rounded-lg border border-border bg-surface p-6 shadow-sm"
        >
          <div className="flex items-start gap-3">
            <TriangleAlert className="mt-0.5 size-5 shrink-0 text-destructive" />
            <div className="space-y-1.5">
              <h1 className="text-base font-semibold">
                {i18n.t("errors.frontendCrashTitle", {
                  defaultValue: "界面遇到了问题",
                })}
              </h1>
              <p className="text-sm leading-6 text-fg-2">
                {i18n.t("errors.frontendCrashMessage", {
                  defaultValue:
                    "已尝试将错误信息写入应用诊断日志。请重新加载界面；如果问题持续，请在提交 Issue 时附上日志。",
                })}
              </p>
            </div>
          </div>
          <Button className="w-full" onClick={() => window.location.reload()}>
            <RefreshCw className="mr-2 size-4" />
            {i18n.t("errors.reloadInterface", {
              defaultValue: "重新加载界面",
            })}
          </Button>
        </section>
      </main>
    );
  }
}
