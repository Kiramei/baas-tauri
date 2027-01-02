import { useCallback, useEffect, useState } from "react";
import { Loader2, Plus, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Modal } from "@/components/ui/Modal";
import { DateTimePicker } from "@/components/DateTimePicker";
import { SettingsGroup, SettingsRow } from "@/components/settings/SettingsControls";
import {
  ConfigurationInput,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";

type Requester = <T>(
  command: string,
  configId?: string,
  payload?: Record<string, unknown>
) => Promise<T>;

type PlanRecord = {
  id: string;
  name: string;
  summary: string;
  changes: Record<string, string>;
  events: Record<string, boolean>;
  updated: string;
  created: string;
};

type ScheduledEntry = { id: string; name: string; at: string; created: string };

type HistoryEntry = {
  when?: string;
  kind?: string;
  name?: string;
  trigger?: string;
  result?: string;
  plan_at?: string;
};

type Template = {
  changes: Record<string, string | boolean>;
  events: Record<string, boolean>;
};

type MonthlySpec = {
  rewarded_times: string;
  scrimmage_times: string;
  rewarded_enabled: boolean;
  scrimmage_enabled: boolean;
};

type MonthlyInfo = {
  expiry: string;
  enabled: boolean;
  expected_state: string | null;
  next_switch: string;
  on?: MonthlySpec | null;
  off?: MonthlySpec | null;
  state_applied: string;
  applied_at: string;
  applied_reason: string;
};

type PlansState = {
  plans: PlanRecord[];
  applied: { plan_name?: string; at?: string };
  scheduled: ScheduledEntry[];
  history: HistoryEntry[];
  monthly: MonthlyInfo;
  task: { installed: boolean; interval_minutes: number; output: string };
  template: Template;
  labels: Record<string, string>;
  fields: string[];
  bool_keys: string[];
  event_keys: string[];
};

const EVENT_ORDER = ["mail", "normal_task", "hard_task", "activity_sweep", "clear_special_task_power"];
const FIELD_LABELS: Record<string, string> = {
  cafe_reward_collect_hour_reward: "领取每小时咖啡厅奖励",
  "TacticalChallengeShopList[6]": "竞技场商店买 30AP",
  "TacticalChallengeShopList[7]": "竞技场商店买 60AP",
  TacticalChallengeShopRefreshTime: "竞技场商店买完刷新次数（0=不刷新）",
  mainlinePriority: "普通关清体力优先级（留空=方案不管这项）",
  hardPriority: "困难关清体力优先级（留空=方案不管这项）",
  activity_sweep_task_number: "活动扫荡关卡数",
  special_task_times: "每日特别委托次数（如 1,1）",
  mail: "启用「查收邮箱」任务",
  normal_task: "启用「普通关清体力」任务",
  hard_task: "启用「困难关清体力」任务",
  activity_sweep: "启用「活动扫荡」任务",
  clear_special_task_power: "启用「每日特别委托」任务",
};
const FIELD_DESCRIPTIONS: Record<string, string> = {
  mainlinePriority: "格式 区域-关卡-次数，多个用逗号分隔，如 29-3-max；留空=不改这项",
  hardPriority: "如 12-3-3,13-3-3；留空=不改这项",
  activity_sweep_task_number: "整数，如 9 或 11",
  special_task_times: "格式 次数,次数，如 1,1",
  TacticalChallengeShopRefreshTime: "整数，0 表示不刷新",
};

const errorText = (failure: unknown) =>
  failure instanceof Error ? failure.message : String(failure ?? "操作失败");

const pad = (n: number) => String(n).padStart(2, "0");
const formatLocal = (iso?: string) => {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
};

export default function PowerPlansPanel({
  configId,
  request,
  disabled,
  settingsRevision = 0,
}: {
  configId?: string;
  request: Requester;
  disabled?: boolean;
  settingsRevision?: number;
}) {
  const [state, setState] = useState<PlansState | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState("");
  const [editOpen, setEditOpen] = useState(false);
  const [editOriginal, setEditOriginal] = useState("");
  const [editName, setEditName] = useState("");
  const [editChanges, setEditChanges] = useState<Record<string, string | boolean>>({});
  const [editEvents, setEditEvents] = useState<Record<string, boolean>>({});
  const [editError, setEditError] = useState("");
  const [schedulePlan, setSchedulePlan] = useState<PlanRecord | null>(null);
  const [scheduleTs, setScheduleTs] = useState<number | null>(null);
  const [scheduleError, setScheduleError] = useState("");
  const [deletePlan, setDeletePlan] = useState<PlanRecord | null>(null);

  const load = useCallback(async () => {
    if (!configId) return;
    setLoading(true);
    try {
      const next = await request<PlansState>("power_plans_state", configId, {});
      setState(next);
      setError("");
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setLoading(false);
    }
  }, [configId, request]);

  useEffect(() => {
    void load();
  }, [load, settingsRevision]);

  const openNew = () => {
    if (!state) return;
    setEditOriginal("");
    setEditName("");
    setEditChanges({ ...state.template.changes });
    setEditEvents({ ...state.template.events });
    setEditError("");
    setEditOpen(true);
  };

  const openEdit = (plan: PlanRecord) => {
    if (!state) return;
    setEditOriginal(plan.name);
    setEditName(plan.name);
    const changes: Record<string, string | boolean> = {};
    for (const key of state.fields) {
      const value = plan.changes?.[key];
      changes[key] = state.bool_keys.includes(key)
        ? value === "1" || value === "true"
        : (value ?? "");
    }
    setEditChanges(changes);
    const events: Record<string, boolean> = {};
    for (const key of EVENT_ORDER) events[key] = Boolean(plan.events?.[key]);
    setEditEvents(events);
    setEditError("");
    setEditOpen(true);
  };

  const run = async (tag: string, fn: () => Promise<void>) => {
    setBusy(tag);
    setError("");
    setMessage("");
    try {
      await fn();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy("");
    }
  };

  const applyPlan = (plan: PlanRecord) =>
    run(`apply:${plan.name}`, async () => {
      const res = await request<{ message?: string }>("power_plan_apply", configId, {
        name: plan.name,
      });
      setMessage(res.message || `已应用体力方案「${plan.name}」`);
      await load();
    });

  const applyMonthly = (which: "on" | "off") =>
    run(`monthly:${which}`, async () => {
      const res = await request<{ message?: string }>("monthly_apply", configId, { state: which });
      setMessage(res.message || "已改");
      await load();
    });

  const saveEdit = () =>
    run("save", async () => {
      const name = editName.trim();
      if (!name) {
        setEditError("方案名不能为空");
        return;
      }
      const payload: Record<string, unknown> = { name };
      if (editOriginal && editOriginal !== name) payload.original_name = editOriginal;
      for (const [key, value] of Object.entries(editChanges)) payload[key] = value;
      for (const [key, value] of Object.entries(editEvents)) payload[key] = value;
      const res = await request<{ message?: string }>("power_plan_save", configId, payload);
      setEditOpen(false);
      setMessage(res.message || "已保存");
      await load();
    });

  const openSchedule = (plan: PlanRecord) => {
    const now = new Date();
    const next = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 4, 0, 0, 0);
    if (next.getTime() <= now.getTime()) next.setDate(next.getDate() + 1);
    setScheduleTs(next.getTime());
    setScheduleError("");
    setSchedulePlan(plan);
  };

  const saveSchedule = () =>
    run("schedule", async () => {
      if (!schedulePlan) return;
      if (scheduleTs === null) {
        setScheduleError("请选择更换时间");
        return;
      }
      const at = new Date(scheduleTs).toISOString();
      const res = await request<{ message?: string }>("power_plan_schedule", configId, {
        name: schedulePlan.name,
        at,
      });
      setSchedulePlan(null);
      setMessage(res.message || "已加入待执行计划");
      await load();
    });

  const cancelSchedule = (entry: ScheduledEntry) =>
    run(`cancel:${entry.id}`, async () => {
      const res = await request<{ message?: string }>("power_plan_schedule_cancel", configId, {
        id: entry.id,
      });
      setMessage(res.message || "已取消");
      await load();
    });

  const runScheduleNow = (entry: ScheduledEntry) =>
    run(`runnow:${entry.id}`, async () => {
      const res = await request<{ message?: string }>("power_plan_schedule_run", configId, {
        id: entry.id,
      });
      setMessage(res.message || "已执行");
      await load();
    });

  const confirmDelete = () =>
    run("delete", async () => {
      if (!deletePlan) return;
      const res = await request<{ message?: string }>("power_plan_delete", configId, {
        name: deletePlan.name,
      });
      setDeletePlan(null);
      setMessage(res.message || "已删除");
      await load();
    });

  const fields = state?.fields ?? [];
  const boolKeys = state?.bool_keys ?? [];
  const labelOf = (key: string) => state?.labels?.[key] || FIELD_LABELS[key] || key;
  const GET_FIELDS = [
    "cafe_reward_collect_hour_reward",
    "TacticalChallengeShopList[6]",
    "TacticalChallengeShopList[7]",
    "TacticalChallengeShopRefreshTime",
  ];
  const USE_PAIRS: [string, string][] = [
    ["mainlinePriority", "normal_task"],
    ["hardPriority", "hard_task"],
    ["activity_sweep_task_number", "activity_sweep"],
    ["special_task_times", "clear_special_task_power"],
  ];
  const eventKeys = state?.event_keys?.length ? state.event_keys : EVENT_ORDER;
  const knownKeys = new Set<string>([...GET_FIELDS, ...USE_PAIRS.flat()]);
  const extraFields = fields.filter((k) => !knownKeys.has(k));
  const extraEvents = eventKeys.filter(
    (k) => k !== "mail" && !USE_PAIRS.some((pair) => pair[1] === k)
  );
  const fieldControl = (key: string) =>
    boolKeys.includes(key) ? (
      <ConfigurationToggle
        key={key}
        label={labelOf(key)}
        checked={Boolean(editChanges[key])}
        onChange={(checked) => setEditChanges((prev) => ({ ...prev, [key]: checked }))}
      />
    ) : (
      <ConfigurationInput
        key={key}
        label={labelOf(key)}
        description={FIELD_DESCRIPTIONS[key] ?? ""}
        value={String(editChanges[key] ?? "")}
        onChange={(event) =>
          setEditChanges((prev) => ({ ...prev, [key]: event.target.value }))
        }
      />
    );
  const eventControl = (key: string) => (
    <ConfigurationToggle
      key={key}
      label={FIELD_LABELS[key] ?? labelOf(key)}
      checked={Boolean(editEvents[key])}
      onChange={(checked) => setEditEvents((prev) => ({ ...prev, [key]: checked }))}
    />
  );
  const monthly = state?.monthly;
  const monthTag = !monthly || !monthly.expected_state
    ? { text: "未设置", cls: "bg-muted text-muted-foreground" }
    : monthly.expected_state === "on"
      ? { text: "有月卡", cls: "bg-emerald-500/15 text-emerald-500" }
      : { text: "无月卡（已过期）", cls: "bg-amber-500/15 text-amber-500" };
  const specText = (spec?: MonthlySpec | null) =>
    spec
      ? `悬赏 ${spec.rewarded_times}（${spec.rewarded_enabled ? "启用" : "关闭"}）+ 交流会 ${spec.scrimmage_times}（${spec.scrimmage_enabled ? "启用" : "关闭"}）`
      : "";
  const monthlyRuleText =
    monthly?.on && monthly?.off
      ? `有月卡 = ${specText(monthly.on)}；无月卡 = ${specText(monthly.off)}。这些次数与开关可在上方「插件设置」里自定义。`
      : "";
  const scheduled = state?.scheduled ?? [];
  const history = state?.history ?? [];

  return (
    <>
      <SettingsGroup title="月卡时间段">
        <div className="space-y-3">
          <div className="space-y-1">
            <SettingsRow label="月卡状态">
              <span className={`rounded px-1.5 py-0.5 text-xs ${monthTag.cls}`}>{monthTag.text}</span>
              {monthly && !monthly.enabled ? (
                <span className="ml-2 text-xs text-muted-foreground">自动切换已关闭</span>
              ) : null}
            </SettingsRow>
            <SettingsRow label="下次自动切换">
              <span className="text-sm tabular-nums">
                {monthly?.next_switch ? `${monthly.next_switch} → 无月卡` : "—"}
              </span>
            </SettingsRow>
            <SettingsRow label="上次已改">
              <span className="text-sm text-muted-foreground">
                {monthly?.state_applied
                  ? `按「${monthly.state_applied === "on" ? "有月卡" : "无月卡"}」改过：${monthly.applied_at}（${monthly.applied_reason}）`
                  : "—"}
              </span>
            </SettingsRow>
          </div>
          <p className="text-xs text-muted-foreground">
            在上面的「月卡到期日」选到期日并设时间点（默认 04:00:00）：到期日次日该时间起算无月卡。
            {monthlyRuleText ? ` ${monthlyRuleText}` : ""}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              disabled={Boolean(disabled) || Boolean(busy)}
              onClick={() => void applyMonthly("on")}
            >
              {busy === "monthly:on" ? <Loader2 className="size-3 animate-spin" /> : null}
              现在按「有月卡」改
            </Button>
            <Button
              size="sm"
              disabled={Boolean(disabled) || Boolean(busy)}
              onClick={() => void applyMonthly("off")}
            >
              {busy === "monthly:off" ? <Loader2 className="size-3 animate-spin" /> : null}
              现在按「无月卡」改
            </Button>
          </div>
        </div>
      </SettingsGroup>

      <SettingsGroup title={`待执行计划（${scheduled.length}）`}>
        <div className="space-y-2">
          {scheduled.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无计划。在下面的体力方案里点「设置更换时间」添加。</p>
          ) : (
            scheduled.map((entry) => (
              <div
                key={entry.id}
                className="flex flex-wrap items-center gap-2 rounded-lg border border-border px-3 py-2"
              >
                <span className="text-sm tabular-nums">{formatLocal(entry.at)}</span>
                <span className="font-medium">{entry.name}</span>
                <span className="ml-auto flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={Boolean(disabled) || Boolean(busy)}
                    onClick={() => void runScheduleNow(entry)}
                  >
                    {busy === `runnow:${entry.id}` ? <Loader2 className="size-3 animate-spin" /> : null}
                    立即执行
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={Boolean(disabled) || Boolean(busy)}
                    onClick={() => void cancelSchedule(entry)}
                  >
                    {busy === `cancel:${entry.id}` ? <Loader2 className="size-3 animate-spin" /> : null}
                    取消
                  </Button>
                </span>
              </div>
            ))
          )}
          <p className="text-xs text-muted-foreground">
            到点由计划任务套用一次（设置时间时已把方案的值存快照，之后改/删方案不影响已计划的这条）。
          </p>
        </div>
      </SettingsGroup>

      <SettingsGroup title="体力方案">
        <div className="space-y-3">
          <p className="text-sm text-muted-foreground">
            每套方案 = 体力获取（咖啡厅每小时奖励、竞技场商店 30AP/60AP/刷新次数）+
            体力消耗（普通关/困难关清体力、活动扫荡、每日特别委托的开关与设置）。 可以一键立刻应用，也可以设置更换时间、到点自动切换。
          </p>
          {loading && !state ? (
            <p className="flex items-center gap-2 text-sm text-muted-foreground">
              <Loader2 className="size-4 animate-spin" />
              加载中…
            </p>
          ) : (
            <div className="space-y-2">
              {(state?.plans ?? []).map((plan) => (
                <div
                  key={plan.id || plan.name}
                  className="space-y-1 rounded-lg border border-border px-3 py-2"
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{plan.name}</span>
                    {state?.applied?.plan_name === plan.name ? (
                      <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-xs text-emerald-500">
                        正在用 {state.applied.at}
                      </span>
                    ) : null}
                    <span className="ml-auto flex flex-wrap gap-2">
                      <Button
                        size="sm"
                        disabled={Boolean(disabled) || Boolean(busy)}
                        onClick={() => void applyPlan(plan)}
                      >
                        {busy === `apply:${plan.name}` ? <Loader2 className="size-3 animate-spin" /> : null}
                        立即应用
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(disabled) || Boolean(busy)}
                        onClick={() => openSchedule(plan)}
                      >
                        设置更换时间
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(disabled) || Boolean(busy)}
                        onClick={() => openEdit(plan)}
                      >
                        编辑
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={Boolean(disabled) || Boolean(busy)}
                        onClick={() => setDeletePlan(plan)}
                      >
                        删除
                      </Button>
                    </span>
                  </div>
                  <p className="wrap-anywhere text-xs text-muted-foreground">{plan.summary}</p>
                </div>
              ))}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <Button size="sm" disabled={Boolean(disabled) || !state} onClick={openNew}>
              <Plus className="size-4" />
              新建方案（按当前配置预填）
            </Button>
            <Button size="sm" variant="outline" disabled={loading} onClick={() => void load()}>
              <RefreshCw className="size-4" />
              刷新
            </Button>
          </div>
        </div>
      </SettingsGroup>

      <SettingsGroup title="执行记录">
        <div className="space-y-1">
          {history.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无记录。</p>
          ) : (
            history.slice(0, 8).map((item, index) => (
              <div key={index} className="flex flex-wrap items-baseline gap-x-2 text-xs">
                <span className="tabular-nums text-muted-foreground">{item.when}</span>
                <span className="text-muted-foreground">
                  [{item.kind === "monthly" ? "月卡" : "方案"}·{item.trigger || ""}]
                </span>
                <span className="font-medium">{item.name}</span>
                <span className="wrap-anywhere text-muted-foreground">{item.result}</span>
              </div>
            ))
          )}
        </div>
      </SettingsGroup>

      {(message || error) && (
        <div className="space-y-1">
          {message ? <p className="wrap-anywhere text-sm text-muted-foreground">{message}</p> : null}
          {error ? <p className="wrap-anywhere text-sm text-destructive">{error}</p> : null}
        </div>
      )}

      <Modal
        isOpen={editOpen}
        onClose={() => setEditOpen(false)}
        title={editOriginal ? `编辑体力方案「${editOriginal}」` : "新建体力方案"}
        width={38}
      >
        <div className="max-h-[70vh] space-y-3 overflow-y-auto pr-1">
          <ConfigurationInput
            label="方案名"
            description="同名=覆盖更新；改成新名字=改名后再存"
            value={editName}
            maxLength={40}
            onChange={(event) => setEditName(event.target.value)}
          />
          <p className="pt-1 text-xs font-semibold text-muted-foreground">体力获取</p>
          {eventKeys.includes("mail") ? eventControl("mail") : null}
          {GET_FIELDS.filter((k) => fields.includes(k)).map(fieldControl)}
          <p className="pt-1 text-xs font-semibold text-muted-foreground">
            体力消耗（每项：参数 + 任务开关）
          </p>
          {USE_PAIRS.map(([fieldKey, eventKey]) => (
            <div key={fieldKey} className="space-y-3 rounded-lg border border-border p-3">
              {fields.includes(fieldKey) ? fieldControl(fieldKey) : null}
              {eventKeys.includes(eventKey) ? eventControl(eventKey) : null}
            </div>
          ))}
          {extraFields.map(fieldControl)}
          {extraEvents.map(eventControl)}
          {editError ? <p className="text-sm text-destructive">{editError}</p> : null}
        </div>
        <div className="mt-4 flex flex-wrap justify-end gap-2">
          <Button variant="outline" disabled={busy === "save"} onClick={() => setEditOpen(false)}>
            取消
          </Button>
          <Button disabled={busy === "save"} onClick={() => void saveEdit()}>
            {busy === "save" ? <Loader2 className="size-4 animate-spin" /> : null}
            保存方案
          </Button>
        </div>
      </Modal>

      <Modal
        isOpen={Boolean(schedulePlan)}
        onClose={() => setSchedulePlan(null)}
        title={schedulePlan ? `设置「${schedulePlan.name}」的更换时间` : "设置更换时间"}
        width={30}
      >
        <div className="space-y-3">
          <p className="text-sm text-muted-foreground">
            到点把这份体力方案应用到当前配置（由计划任务执行，只套用一次；可设多条）。
          </p>
          <div className="space-y-1">
            <p className="text-sm font-medium">生效时间（本机时区）</p>
            <DateTimePicker value={scheduleTs} onChange={(ts) => setScheduleTs(ts)} />
          </div>
          {scheduleError ? <p className="text-sm text-destructive">{scheduleError}</p> : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="outline" onClick={() => setSchedulePlan(null)}>
              取消
            </Button>
            <Button disabled={busy === "schedule"} onClick={() => void saveSchedule()}>
              {busy === "schedule" ? <Loader2 className="size-4 animate-spin" /> : null}
              确定
            </Button>
          </div>
        </div>
      </Modal>

      <Modal
        isOpen={Boolean(deletePlan)}
        onClose={() => setDeletePlan(null)}
        title="删除体力方案"
        width={28}
      >
        <div className="space-y-3">
          <p className="text-sm">
            删除「{deletePlan?.name}」？已经计划的不受影响（设置时间时已存好值）。
          </p>
          <div className="flex flex-wrap justify-end gap-2">
            <Button variant="outline" onClick={() => setDeletePlan(null)}>
              取消
            </Button>
            <Button
              variant="destructive"
              disabled={busy === "delete"}
              onClick={() => void confirmDelete()}
            >
              {busy === "delete" ? <Loader2 className="size-4 animate-spin" /> : null}
              删除
            </Button>
          </div>
        </div>
      </Modal>
    </>
  );
}
