import { describe, expect, test } from "bun:test";
import { resolveTransportMode } from "../../src/transport/factory";

describe("resolveTransportMode", () => {
  test("defaults to WebSocket on desktop, including macOS", () => {
    for (const capabilities of [{ sharedMemory: true }, {}, { macos: true }]) {
      const desktop = { ...capabilities, android: false, tauri: true };
      expect(resolveTransportMode(undefined, desktop)).toBe("websocket");
      expect(resolveTransportMode("invalid", desktop)).toBe("websocket");
    }
  });

  test("keeps supported desktop choices and falls back for unsupported IPC", () => {
    const desktop = { android: false, tauri: true, sharedMemory: true };
    expect(resolveTransportMode("shm", desktop)).toBe("shm");
    expect(resolveTransportMode("pipe", desktop)).toBe("pipe");
    expect(resolveTransportMode("websocket", desktop)).toBe("websocket");
    expect(resolveTransportMode("shm", { ...desktop, sharedMemory: false })).toBe("pipe");

    const macos = { ...desktop, macos: true };
    expect(resolveTransportMode("shm", macos)).toBe("shm");
    expect(resolveTransportMode("pipe", macos)).toBe("shm");
    expect(resolveTransportMode("websocket", macos)).toBe("websocket");
  });

  test("defaults to Pipe on Android and accepts WebSocket", () => {
    const android = { android: true, tauri: true, sharedMemory: true };
    expect(resolveTransportMode(undefined, android)).toBe("pipe");
    expect(resolveTransportMode("pipe", android)).toBe("pipe");
    expect(resolveTransportMode("shm", android)).toBe("pipe");
    expect(resolveTransportMode("websocket", android)).toBe("websocket");
  });

  test("forces WebSocket for WebUI", () => {
    expect(resolveTransportMode("pipe", { android: false, tauri: false })).toBe("websocket");
    expect(resolveTransportMode("pipe", { android: true, tauri: false })).toBe("websocket");
  });
});
