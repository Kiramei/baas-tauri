import { useEffect, useRef, useState } from "react";
import { configurationHistory } from "@/shared/useConfigurationDraft";
import { useWebSocketStore } from "@/store/WebsocketStore";

/** A review closes when the confirmed fields arrive together in the Sync store. */
export function useReviewSave(id: string, section: "schedule" | "shop") {
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const cancel = useRef<(() => void) | void>(undefined);

  useEffect(() => {
    if (!saving) return;
    const timer = window.setTimeout(() => {
      setFailed(true);
      setSaving(false);
    }, 12000);
    return () => {
      window.clearTimeout(timer);
      cancel.current?.();
    };
  }, [saving]);

  const save = (patch: Record<string, unknown>) => {
    if (saving) return;
    setFailed(false);
    try {
      // Pending autosaves would otherwise keep the editor on its pre-review draft.
      configurationHistory.flush(id, section);
      cancel.current = useWebSocketStore.getState().modify(`${id}::config`, patch);
      setSaving(true);
    } catch {
      setFailed(true);
    }
  };
  return { saving, failed, save };
}
