import { useEffect, type RefObject } from "react";
import { Undo2, Redo2 } from "lucide-react";
import { IconTooltip } from "@/components/ui/Tooltip";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { useConfigurationHistoryActions } from "@/shared/useConfigurationHistoryActions";
import type { ConfigurationHistorySection } from "@/shared/ConfigurationHistory";
import { useApplicationShortcuts } from "@/shared/useApplicationShortcuts";
import {
  applicationShortcutMatches,
  normalizeApplicationShortcut,
} from "@/shared/ApplicationShortcuts";
import StorageUtil from "@/shared/StorageManager";
import type { HotkeyConfig } from "@/components/HotkeyConfig";

export function ConfigurationHistoryControls({
  profileId,
  rootRef,
  onApplied,
}: {
  profileId: string;
  rootRef: RefObject<HTMLElement | null>;
  onApplied: (section: ConfigurationHistorySection) => void;
}) {
  const { t } = useAppTranslation();
  const history = useConfigurationHistoryActions(profileId);
  const applicationShortcuts = useApplicationShortcuts();
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const root = rootRef.current;
      if (
        !root?.getClientRects().length ||
        root.closest("[aria-hidden='true']") ||
        event.defaultPrevented ||
        event.isComposing ||
        document.querySelector("[aria-modal='true'],[role='dialog'],[role='alertdialog']")
      )
        return;
      const mac = /Mac|iPhone|iPad/.test(navigator.platform || "");
      const target = event.target instanceof Element ? event.target : null;
      if (
        target?.closest("input,textarea,select,[contenteditable='true']") &&
        !target.closest(".configuration-editor")
      )
        return;
      const action = (["undo", "redo"] as const).find((id) =>
        applicationShortcutMatches(event, id, applicationShortcuts.bindings, mac)
      );
      if (!action) return;
      let profileBindings: HotkeyConfig[] = [];
      try {
        const saved = StorageUtil.get<HotkeyConfig[]>("hotkeys");
        profileBindings = Array.isArray(saved) ? saved : [];
      } catch {
        /* Defaults are available before storage initializes. */
      }
      if (
        profileBindings.some(
          (binding) =>
            binding.enabled !== false &&
            binding.value &&
            normalizeApplicationShortcut(binding.value, mac) ===
              normalizeApplicationShortcut(applicationShortcuts.bindings[action], mac)
        )
      )
        return;
      event.preventDefault();
      const section = history[action]();
      if (section) onApplied(section);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [applicationShortcuts.bindings, history.undo, history.redo, onApplied, rootRef]);
  return (
    <div className="configuration-history" role="group" aria-label={t("configuration.history")}>
      <IconTooltip
        content={`${t("edit.undo")}${applicationShortcuts.bindings.undo ? ` (${applicationShortcuts.shortcutLabel("undo")})` : ""}`}
      >
        <button
          type="button"
          aria-label={t("edit.undo")}
          disabled={!history.canUndo}
          onClick={() => {
            const section = history.undo();
            if (section) onApplied(section);
          }}
        >
          <Undo2 size={16} />
        </button>
      </IconTooltip>
      <IconTooltip
        content={`${t("edit.redo")}${applicationShortcuts.bindings.redo ? ` (${applicationShortcuts.shortcutLabel("redo")})` : ""}`}
      >
        <button
          type="button"
          aria-label={t("edit.redo")}
          disabled={!history.canRedo}
          onClick={() => {
            const section = history.redo();
            if (section) onApplied(section);
          }}
        >
          <Redo2 size={16} />
        </button>
      </IconTooltip>
    </div>
  );
}
