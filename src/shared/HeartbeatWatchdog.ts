import type { BackendTransportMode } from "@/transport/types";

/** A new authenticated connection gets a full grace period before recovery. */
export class HeartbeatWatchdog {
  private mode?: BackendTransportMode;
  private phase?: string;
  private heartbeat?: number;
  private hidden = false;
  private lastTickAt?: number;

  constructor(private lastSeenAt: number) {}

  update(mode: BackendTransportMode, phase: string, heartbeat: number, now: number): void {
    if (
      mode !== this.mode ||
      phase !== this.phase ||
      heartbeat !== this.heartbeat ||
      now < this.lastSeenAt
    ) {
      this.lastSeenAt = now;
    }
    this.mode = mode;
    this.phase = phase;
    this.heartbeat = heartbeat;
  }

  /** Treat the current moment as a fresh last-seen baseline. */
  rearm(now: number): void {
    this.lastSeenAt = now;
    if (!this.hidden) {
      this.lastTickAt = now;
    }
  }

  /** Track visibility transitions so returning to foreground gets a fresh grace window. */
  setHidden(hidden: boolean, now: number): void {
    if (hidden) {
      this.hidden = true;
      this.lastTickAt = undefined;
      return;
    }

    if (this.hidden) {
      this.hidden = false;
      this.lastSeenAt = now;
      this.lastTickAt = now;
      return;
    }

    if (this.lastTickAt === undefined) {
      this.lastTickAt = now;
    }
  }

  /** While the page is hidden, timers are throttled and a stale heartbeat is expected, not a dead transport. */
  shouldRecover(now: number, hidden = false): boolean {
    if (hidden) {
      this.setHidden(true, now);
      return false;
    }

    if (this.hidden) {
      this.setHidden(false, now);
      return false;
    }

    if (now < this.lastSeenAt) {
      this.lastSeenAt = now;
      return false;
    }

    return (
      this.mode === "websocket" && this.phase === "authenticated" && now - this.lastSeenAt > 5000
    );
  }

  /** Evaluate a periodic tick and re-arm across hidden periods, sleep/throttle gaps, and clock rollbacks. */
  poll(now: number, hidden = false, maxTickGapMs = 4000): boolean {
    if (hidden) {
      this.setHidden(true, now);
      return false;
    }

    if (this.hidden) {
      this.setHidden(false, now);
      return false;
    }

    if (this.lastTickAt !== undefined) {
      const elapsed = now - this.lastTickAt;
      if (elapsed < 0 || elapsed > maxTickGapMs) {
        this.lastSeenAt = now;
        this.lastTickAt = now;
        return false;
      }
    }

    this.lastTickAt = now;
    return this.shouldRecover(now, false);
  }
}
