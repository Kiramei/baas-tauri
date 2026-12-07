import { pluginJsonEqual, type JsonValue, type PluginSettings } from "./Plugins";

type Values = PluginSettings["values"];
type SaveStatus = { state: "idle" | "saving" | "saved" } | { state: "error"; error: unknown };

/** Coalesce edits and send one revision-checked write at a time for this profile. */
export class PluginSettingsAutosave {
  private settings: PluginSettings | null = null;
  private queued: Values | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private writing: Promise<boolean> | null = null;
  private status: SaveStatus = { state: "idle" };
  private readonly listeners = new Set<() => void>();

  constructor(
    private readonly writeSettings: (
      revision: number,
      values: Record<string, JsonValue>
    ) => Promise<PluginSettings>
  ) {}

  getSnapshot = () => this.status;

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  load(settings: PluginSettings) {
    this.settings = settings;
    this.queued = null;
    clearTimeout(this.timer);
    this.publish({ state: "idle" });
  }

  schedule(values: Values | null) {
    clearTimeout(this.timer);
    this.queued = values;
    if (values && (!pluginJsonEqual(values, this.settings?.values) || this.writing)) {
      this.publish({ state: "saving" });
      this.timer = setTimeout(() => void this.flush(), 300);
    } else if (!this.writing && this.status.state === "saving") {
      this.publish({ state: "idle" });
    }
  }

  flush(values?: Values): Promise<boolean> {
    clearTimeout(this.timer);
    if (values) this.queued = values;
    if (this.writing)
      return this.writing.then((saved) => saved && (this.queued ? this.flush() : true));
    if (!this.queued) return Promise.resolve(this.status.state !== "error");
    const writing = Promise.resolve()
      .then(() => this.drain())
      .finally(() => {
        this.writing = null;
      });
    this.writing = writing;
    return writing;
  }

  private async drain() {
    let settings = this.settings;
    if (!settings) return false;
    let updated = false;
    try {
      while (this.queued) {
        clearTimeout(this.timer);
        const values = this.queued;
        this.queued = null;
        if (pluginJsonEqual(settings.values, values)) continue;
        this.publish({ state: "saving" });
        settings = await this.writeSettings(settings.revision, values);
        this.settings = settings;
        updated = true;
      }
      if (updated) this.publish({ state: "saved" });
      else if (this.status.state === "saving" || this.status.state === "error") {
        this.publish({ state: "idle" });
      }
      return true;
    } catch (error) {
      clearTimeout(this.timer);
      this.queued = null;
      this.publish({ state: "error", error });
      return false;
    }
  }

  private publish(status: SaveStatus) {
    if (this.status.state === status.state && status.state !== "error") return;
    this.status = status;
    for (const listener of this.listeners) listener();
  }
}
