import React, { useEffect, useRef, useState } from "react";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useGlobalLogStore } from "@/store/GlobalLogStore";
import { formatIsoToReadableTime } from "@/shared/GlobalUtilities.ts";
import { resolveHttpBase, useWebSocketStore } from "@/store/WebsocketStore";
import { useUISetting } from "@/context/UISettingsProvider.tsx";
import { getAndroidAutoPassword } from "@/shared/AndroidAuth";
import StartupShellHandoff from "@/components/StartupShellHandoff";
import { createStartupAuthRetry } from "@/shared/StartupAuthRetry";

const baseUrl = import.meta.env.BASE_URL;
const AndroidInstallStepper = React.lazy(
  () => import("@/android/components/AndroidInstallStepper")
);
const PasswordInputModal = React.lazy(() => import("@/components/PasswordInputModal.tsx"));

interface LoadingPageProps {
  message?: string;
}

const statusColorMap: Record<string, string> = {
  INFO: "var(--muted-foreground)",
  WARNING: "var(--color-yellow-500)",
  ERROR: "var(--color-red-500)",
  CRITICAL: "var(--color-purple-500)",
};

/** Renders the auto scroll terminal component. */
export function AutoScrollTerminal({ children }: { children: React.ReactNode }) {
  const endRef = useRef<HTMLDivElement>(null);
  const lowPerformanceMode = useUISetting((settings) => settings.lowPerformanceMode);

  useEffect(() => {
    endRef.current?.scrollIntoView({
      behavior: lowPerformanceMode ? "auto" : "smooth",
    });
  }, [children, lowPerformanceMode]);

  return (
    <div className="w-full h-full scrollbar-hide font-mono overflow-auto p-4 text-xs leading-5 text-muted-foreground">
      {children}
      <div ref={endRef} />
    </div>
  );
}

/** Renders the loading page component. */
const LoadingPage: React.FC<LoadingPageProps> = ({ message }) => {
  const { t } = useAppTranslation();
  const androidAuthResetAttemptedRef = useRef(false);
  const [authRetry] = useState(() => createStartupAuthRetry(__WITH_WEBUI__));
  const globalLogData = useGlobalLogStore((state) => state.globalLogData);
  const authPhase = useWebSocketStore((state) => state._auth_phase);
  const authError = useWebSocketStore((state) => state._auth_error);
  const serverInitialized = useWebSocketStore((state) => state._server_initialized);
  const serverVerified = useWebSocketStore((state) => state._server_verified);
  const startAuthFlow = useWebSocketStore((state) => state.startAuthFlow);
  const submitPassword = useWebSocketStore((state) => state.submitPassword);

  useEffect(() => {
    if (authPhase === "authenticated" || authPhase === "waiting_password") {
      authRetry.reset();
    }
    if (authPhase === "idle" || authPhase === "revoked") {
      return authRetry.schedule(() => {
        void startAuthFlow();
      });
    }
  }, [authPhase, authRetry, startAuthFlow]);

  useEffect(() => {
    if (!__WITH_ANDROID__) return;
    if (authPhase !== "waiting_password") return;
    void submitPassword(getAndroidAutoPassword());
  }, [authPhase, submitPassword]);

  useEffect(() => {
    if (!__WITH_ANDROID__) return;
    if (androidAuthResetAttemptedRef.current) return;
    if (!authError?.includes("Password proof verification failed")) return;
    androidAuthResetAttemptedRef.current = true;
    const password = getAndroidAutoPassword();
    void fetch(`${resolveHttpBase()}/android/reset-auth`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ password }),
    }).finally(() => {
      void startAuthFlow();
    });
  }, [authError, startAuthFlow]);

  const loadingMessage =
    authPhase === "control_connecting"
      ? t("connection.connecting")
      : authPhase === "resuming"
        ? t("connection.resuming")
        : authPhase === "initializing"
          ? t("connection.initializing")
          : authPhase === "authenticating"
            ? t("connection.authenticating")
            : (message ?? t("common.loading"));

  if (__WITH_ANDROID__)
    return (
      <React.Suspense fallback={null}>
        <StartupShellHandoff>
          <AndroidInstallStepper history={globalLogData} />
        </StartupShellHandoff>
      </React.Suspense>
    );

  return (
    <>
      <div className="absolute inset-0 flex min-h-0 flex-col overflow-hidden bg-background text-foreground">
        <div className="flex min-h-44 flex-1 flex-col items-center justify-center gap-5 px-6 py-10">
          <img
            src={`${baseUrl}images/logo.png`}
            alt="BAAS"
            className="h-14 w-14 rounded-2xl object-contain"
          />
          <div className="max-w-lg space-y-2 text-center">
            <h1 className="text-xl font-semibold tracking-tight">BAAS</h1>
            <p
              className="flex items-center justify-center gap-2 text-sm text-muted-foreground"
              role="status"
            >
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-current" />
              {loadingMessage}
            </p>
          </div>
        </div>

        <div className="mx-4 mb-4 h-44 min-h-24 shrink-0 overflow-hidden rounded-xl border border-border bg-secondary/30 sm:mx-8 sm:mb-6">
          <AutoScrollTerminal>
            {globalLogData.map((log, idx) => (
              <div className="flex gap-3" key={`${log.time}-${idx}`}>
                <div className="w-18 shrink-0 tabular-nums">
                  {formatIsoToReadableTime(log.time)}
                </div>
                <div className="w-14 shrink-0" style={{ color: statusColorMap[log.level] }}>
                  {log.level}
                </div>
                <div
                  className="min-w-0 flex-1 whitespace-pre-wrap break-words"
                  style={{ color: log.level === "INFO" ? "inherit" : statusColorMap[log.level] }}
                >
                  {log.message}
                </div>
              </div>
            ))}
          </AutoScrollTerminal>
        </div>
      </div>

      {!__WITH_ANDROID__ && (
        <React.Suspense fallback={null}>
          <PasswordInputModal
            open={
              authPhase === "server_verified" ||
              authPhase === "waiting_password" ||
              authPhase === "initializing" ||
              authPhase === "authenticating"
            }
            setupMode={!serverInitialized}
            serverVerified={serverVerified}
            submitting={authPhase === "initializing" || authPhase === "authenticating"}
            error={authError}
            onConfirm={async (password: string) => {
              await submitPassword(password);
            }}
          />
        </React.Suspense>
      )}
    </>
  );
};

export default LoadingPage;
