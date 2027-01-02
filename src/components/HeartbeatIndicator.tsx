import { useEffect, useRef, type ComponentProps } from "react";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { useTranslation } from "react-i18next";
import { HeartbeatWatchdog } from "@/shared/HeartbeatWatchdog";
import { formatBackendConnectionStatus } from "@/shared/BackendConnectionStatus";
import {
  markBackendHeartbeatTimeout,
  useBackendConnectionStatus,
} from "@/shared/useBackendConnectionStatus";
import { cn } from "@/shared/cn";

const isPageHidden = () => document.hidden || document.visibilityState === "hidden";

/** One persistent logo badge also owns heartbeat recovery, including on small screens. */
export default function HeartbeatIndicator({ className, ...props }: ComponentProps<"span">) {
  const { t } = useTranslation();
  const status = useBackendConnectionStatus();
  const recoverTransport = useWebSocketStore((state) => state.recoverTransport);
  const watchdog = useRef(new HeartbeatWatchdog(0));

  useEffect(() => {
    let previousMode: string | undefined;
    let previousAuth: string | undefined;
    let previousHeartbeat: number | undefined;
    const syncWatchdog = (now: number) => {
      const state = useWebSocketStore.getState();
      if (
        state.transportMode !== previousMode ||
        state._auth_phase !== previousAuth ||
        state._heartbeat_time !== previousHeartbeat
      ) {
        markBackendHeartbeatTimeout(null);
        previousMode = state.transportMode;
        previousAuth = state._auth_phase;
        previousHeartbeat = state._heartbeat_time;
      }
      watchdog.current.update(state.transportMode, state._auth_phase, state._heartbeat_time, now);
    };
    const handleStoreChange = () => {
      syncWatchdog(Date.now());
    };
    const handleVisibilityChange = () => {
      watchdog.current.setHidden(isPageHidden(), Date.now());
    };

    const initialNow = Date.now();
    syncWatchdog(initialNow);
    watchdog.current.setHidden(isPageHidden(), initialNow);

    const unsubscribe = useWebSocketStore.subscribe(handleStoreChange);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    const checkInterval = setInterval(() => {
      const now = Date.now();
      syncWatchdog(now);
      if (watchdog.current.poll(now, isPageHidden())) {
        markBackendHeartbeatTimeout(useWebSocketStore.getState()._heartbeat_time);
        void recoverTransport().catch((error) => {
          console.error("[heartbeat] transport recovery failed", error);
        });
      }
    }, 1000);
    return () => {
      clearInterval(checkInterval);
      unsubscribe();
      document.removeEventListener("visibilitychange", handleVisibilityChange);
    };
  }, [recoverTransport]);

  return (
    <span
      {...props}
      role="status"
      className={cn("size-1.5 shrink-0 rounded-full", className)}
      style={{
        ...props.style,
        backgroundColor: status === "connected" ? "#30a46c" : "var(--muted-foreground)",
      }}
    >
      <span className="sr-only">{formatBackendConnectionStatus(status, t)}</span>
    </span>
  );
}
