import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { eventNameKey } from "@/shared/I18nKeys";
import { useWebSocketStore } from "@/store/WebsocketStore";
import { runStageTaskAfterSave, StageLaunchError } from "@/features/upstreamConfig";
import type { ProfileProps } from "@/types/app";

const noPendingChanges = () => {};

export function useProfileTask<Task extends string>(
  profileId: string,
  setActivePage?: ProfileProps["setActivePage"]
) {
  const { t } = useAppTranslation();
  const [pendingTask, setPendingTask] = useState<Task | null>(null);
  const pendingAction = useRef<AbortController | null>(null);
  useEffect(() => {
    setPendingTask(null);
    return () => {
      const controller = pendingAction.current;
      pendingAction.current = null;
      controller?.abort();
    };
  }, [profileId]);

  const runTask = async (
    task: Task,
    expected: Record<string, unknown> = {},
    flush = noPendingChanges
  ) => {
    if (pendingAction.current) return;
    const controller = new AbortController();
    pendingAction.current = controller;
    setPendingTask(task);
    try {
      const result = await runStageTaskAfterSave(
        useWebSocketStore.getState,
        profileId,
        task,
        expected,
        flush,
        { signal: controller.signal }
      );
      if (controller.signal.aborted) return;
      if (result === "already-running") {
        toast.info(t("stage.executionAlreadyRunning"));
        return;
      }
      toast(t("stage.taskTriggerStart"), {
        description: t("stage.taskTriggered", { task: t(eventNameKey(task)) }),
      });
      setActivePage?.("home");
    } catch (error) {
      if (controller.signal.aborted) return;
      toast.error(
        error instanceof StageLaunchError && error.code === "session_changed"
          ? t("stage.executionSessionChanged")
          : error instanceof StageLaunchError &&
              error.code === "save_unconfirmed" &&
              Object.keys(expected).length
            ? t("stage.executionSaveUnconfirmed")
            : t("stage.executionFailed")
      );
    } finally {
      if (pendingAction.current === controller) {
        pendingAction.current = null;
        setPendingTask(null);
      }
    }
  };
  return { pendingTask, runTask };
}
