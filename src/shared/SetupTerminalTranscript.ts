import { invoke } from "@/shared/TauriInvoke";

interface SetupTerminalSnapshot {
  sessionId?: string;
  transcript?: { revision: number; text: string };
}

export function readSetupTerminalTranscript(afterTranscriptRevision = 0) {
  return invoke<SetupTerminalSnapshot>("updater_terminal_snapshot", { afterTranscriptRevision });
}

export function finishTerminalCapture(sessionId: string) {
  void invoke("updater_finish_terminal_capture", { sessionId }).catch((error) => {
    console.warn("Could not finish capturing the setup transcript", error);
  });
}
