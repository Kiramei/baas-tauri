import { describe, expect, test } from "bun:test";
import { HeartbeatWatchdog } from "../../src/shared/HeartbeatWatchdog";

describe("heartbeat recovery grace", () => {
  test("a same-mode switch and zero heartbeat grant a fresh grace period", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    expect(watchdog.shouldRecover(6000)).toBe(true);
    watchdog.update("websocket", "control_connecting", 0, 6000);
    expect(watchdog.shouldRecover(60_000)).toBe(false);
    watchdog.update("websocket", "authenticated", 0, 60_000);
    expect(watchdog.shouldRecover(65_000)).toBe(false);
    expect(watchdog.shouldRecover(65_001)).toBe(true);
  });
  test("polling does not extend grace, while a new heartbeat does", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    watchdog.update("websocket", "authenticated", 100, 4000);
    expect(watchdog.shouldRecover(5001)).toBe(true);
    watchdog.update("websocket", "authenticated", 200, 5001);
    expect(watchdog.shouldRecover(10_001)).toBe(false);
    expect(watchdog.shouldRecover(10_002)).toBe(true);
  });
  test("native modes and unauthenticated phases never trigger heartbeat restarts", () => {
    const watchdog = new HeartbeatWatchdog(0);
    for (const mode of ["pipe", "shm"] as const) {
      watchdog.update(mode, "authenticated", 0, 0);
      expect(watchdog.shouldRecover(100_000)).toBe(false);
    }
    for (const phase of ["idle", "control_connecting", "resuming", "waiting_password", "revoked"]) {
      watchdog.update("websocket", phase, 0, 0);
      expect(watchdog.shouldRecover(100_000)).toBe(false);
    }
  });
  test("a hidden page never triggers recovery and auto-rearms even before visibilitychange", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    expect(watchdog.shouldRecover(60_000, true)).toBe(false);
    expect(watchdog.shouldRecover(60_000, false)).toBe(false);
    expect(watchdog.shouldRecover(65_000, false)).toBe(false);
    expect(watchdog.shouldRecover(65_001, false)).toBe(true);

    const polled = new HeartbeatWatchdog(0);
    polled.update("websocket", "authenticated", 100, 0);
    polled.setHidden(false, 0);
    expect(polled.poll(1000, false)).toBe(false);
    polled.setHidden(true, 1000);
    expect(polled.poll(60_000, false)).toBe(false);
    // Late visibilitychange after poll already observed visible must not extend the grace window.
    polled.setHidden(false, 60_500);
    for (const now of [61_000, 62_000, 63_000, 64_000, 65_000]) {
      expect(polled.poll(now, false)).toBe(false);
    }
    expect(polled.poll(65_001, false)).toBe(true);
  });
  test("mounting while hidden rearms on first transition to visible", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    watchdog.setHidden(true, 0);
    expect(watchdog.poll(60_000, true)).toBe(false);
    expect(watchdog.poll(60_500, false)).toBe(false);
    for (const now of [61_500, 62_500, 63_500, 64_500, 65_500]) {
      expect(watchdog.poll(now, false)).toBe(false);
    }
    expect(watchdog.poll(65_501, false)).toBe(true);
  });
  test("visibilitychange setHidden(false) and rearm reset grace without extending an already visible window", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    watchdog.setHidden(true, 1000);
    watchdog.setHidden(false, 100_000);
    for (const now of [101_000, 102_000, 103_000]) {
      expect(watchdog.poll(now, false)).toBe(false);
    }
    watchdog.setHidden(false, 103_500);
    expect(watchdog.poll(104_000, false)).toBe(false);
    expect(watchdog.poll(105_000, false)).toBe(false);
    expect(watchdog.poll(105_001, false)).toBe(true);

    const rearmed = new HeartbeatWatchdog(0);
    rearmed.update("websocket", "authenticated", 100, 0);
    rearmed.setHidden(false, 0);
    expect(rearmed.poll(1000, false)).toBe(false);
    rearmed.rearm(100_000);
    for (const now of [101_000, 102_000, 103_000, 104_000, 105_000]) {
      expect(rearmed.poll(now, false)).toBe(false);
    }
    expect(rearmed.poll(105_001, false)).toBe(true);
  });
  test("visible sleep or timer throttling gaps rearm and still detect a dead backend afterward", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    watchdog.setHidden(false, 0);
    expect(watchdog.poll(1000, false)).toBe(false);
    expect(watchdog.poll(2000, false)).toBe(false);
    // A tick gap > 4000ms while visible indicates sleep or timer throttling, not a dead backend.
    expect(watchdog.poll(12_000, false)).toBe(false);
    for (const now of [13_000, 14_000, 15_000, 16_000, 17_000]) {
      expect(watchdog.poll(now, false)).toBe(false);
    }
    expect(watchdog.poll(17_001, false)).toBe(true);

    const boundary = new HeartbeatWatchdog(0);
    boundary.update("websocket", "authenticated", 100, 0);
    boundary.setHidden(false, 0);
    expect(boundary.poll(2000, false)).toBe(false);
    expect(boundary.poll(6000, false)).toBe(true);

    const throttled = new HeartbeatWatchdog(0);
    throttled.update("websocket", "authenticated", 100, 0);
    throttled.setHidden(false, 0);
    expect(throttled.poll(2000, false)).toBe(false);
    expect(throttled.poll(6001, false)).toBe(false);
  });
  test("normal 1s foreground polling still triggers recovery after 5000ms without heartbeat", () => {
    const watchdog = new HeartbeatWatchdog(0);
    watchdog.update("websocket", "authenticated", 100, 0);
    watchdog.setHidden(false, 0);
    for (const now of [1000, 2000, 3000, 4000, 5000]) {
      watchdog.update("websocket", "authenticated", 100, now);
      expect(watchdog.poll(now, false)).toBe(false);
    }
    watchdog.update("websocket", "authenticated", 100, 5001);
    expect(watchdog.poll(5001, false)).toBe(true);
  });
  test("clock rollbacks clamp baselines without permanently suppressing timeout detection", () => {
    const direct = new HeartbeatWatchdog(10_000);
    direct.update("websocket", "authenticated", 100, 10_000);
    expect(direct.shouldRecover(4000, false)).toBe(false);
    expect(direct.shouldRecover(9000, false)).toBe(false);
    expect(direct.shouldRecover(9001, false)).toBe(true);

    const polled = new HeartbeatWatchdog(0);
    polled.update("websocket", "authenticated", 100, 10_000);
    polled.setHidden(false, 10_000);
    expect(polled.poll(11_000, false)).toBe(false);
    polled.update("websocket", "authenticated", 100, 4000);
    expect(polled.poll(4000, false)).toBe(false);
    for (const now of [5000, 6000, 7000, 8000, 9000]) {
      expect(polled.poll(now, false)).toBe(false);
    }
    expect(polled.poll(9001, false)).toBe(true);

    const tickOnlyRollback = new HeartbeatWatchdog(0);
    tickOnlyRollback.update("websocket", "authenticated", 100, 10_000);
    tickOnlyRollback.setHidden(false, 10_000);
    for (const now of [11_000, 12_000, 13_000]) {
      expect(tickOnlyRollback.poll(now, false)).toBe(false);
    }
    // Roll back below lastTickAt (13_000) while staying above lastSeenAt (10_000).
    tickOnlyRollback.update("websocket", "authenticated", 100, 11_500);
    expect(tickOnlyRollback.poll(11_500, false)).toBe(false);
    for (const now of [12_500, 13_500, 14_500, 15_500, 16_500]) {
      expect(tickOnlyRollback.poll(now, false)).toBe(false);
    }
    expect(tickOnlyRollback.poll(16_501, false)).toBe(true);
  });
});
