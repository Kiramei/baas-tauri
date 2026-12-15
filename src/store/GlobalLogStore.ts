import { create } from "zustand";
import { LogItem } from "@/types/app";
import { archiveLogs } from "./LaunchLog";

interface GlobalLogInterface {
  globalLogData: LogItem[];

  appendGlobalLog: (log: LogItem) => void;
  appendGlobalLogs: (logs: LogItem[]) => void;
}

export const useGlobalLogStore = create<GlobalLogInterface>((set) => ({
  globalLogData: [],
  appendGlobalLog: (log: LogItem) => {
    archiveLogs([{ ...log, scope: "client" }]);
    set((state) => {
      return { globalLogData: [...state.globalLogData, log] };
    });
  },
  appendGlobalLogs: (logs: LogItem[]) => {
    if (logs.length === 0) return;
    set((state) => ({ globalLogData: [...state.globalLogData, ...logs] }));
  },
}));
