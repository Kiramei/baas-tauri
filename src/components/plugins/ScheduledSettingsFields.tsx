import * as React from "react";
import { Calendar as CalendarIcon } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Calendar } from "@/components/ui/Calendar";
import { FormInput } from "@/components/ui/FormInput";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/Popover";
import { ConfigurationRow } from "@/components/configuration/ConfigurationControls";
import { DateTimePicker } from "@/components/DateTimePicker";
import type { PluginCustomField } from "@/components/plugins/PluginSchemaForm";

const pad = (n: number) => String(n).padStart(2, "0");
const DEFAULT_TIME = "04:00:00";
const TIME_RE = /^([01]\d|2[0-3]):[0-5]\d(?::[0-5]\d)?$/;

type ParsedExpiry = { day: Date; time: string };

/** 解析月卡到期日：兼容旧的 YYYY-MM-DD（时间默认 04:00:00）和 YYYY-MM-DDTHH:MM:SS */
const parseExpiry = (value: string | undefined): ParsedExpiry | null => {
  const text = (value ?? "").trim();
  if (!text) return null;
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (m) {
    const day = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
    return Number.isNaN(day.getTime()) ? null : { day, time: DEFAULT_TIME };
  }
  const dt = new Date(text);
  if (Number.isNaN(dt.getTime())) return null;
  return {
    day: dt,
    time: `${pad(dt.getHours())}:${pad(dt.getMinutes())}:${pad(dt.getSeconds())}`,
  };
};

const toExpiryString = (day: Date, time: string) => {
  const parts = time.split(":").map((x) => parseInt(x, 10));
  const h = parts[0] || 0;
  const mi = parts[1] || 0;
  const s = parts[2] || 0;
  return `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())}T${pad(h)}:${pad(mi)}:${pad(s)}`;
};

/** 月卡到期日：日历选日期 + 时间点（默认 04:00:00），可清空 */
function MonthCardExpiryPicker({
  value,
  onChange,
  disabled,
}: {
  value: string;
  onChange: (v: string) => void;
  disabled?: boolean;
}) {
  const [open, setOpen] = React.useState(false);
  const parsed = parseExpiry(value);
  const [localTime, setLocalTime] = React.useState(parsed ? parsed.time : DEFAULT_TIME);

  React.useEffect(() => {
    setLocalTime(parsed ? parsed.time : DEFAULT_TIME);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [value]);

  const display = parsed
    ? `${parsed.day.getFullYear()}-${pad(parsed.day.getMonth() + 1)}-${pad(parsed.day.getDate())}`
    : "";

  const handleDate = (day?: Date) => {
    if (!day) return;
    onChange(toExpiryString(day, TIME_RE.test(localTime) ? localTime : DEFAULT_TIME));
    setOpen(false);
  };

  const handleTime = (event: React.ChangeEvent<HTMLInputElement>) => {
    const val = event.target.value;
    setLocalTime(val);
    if (!parsed || !TIME_RE.test(val)) return;
    onChange(toExpiryString(parsed.day, val.length === 5 ? `${val}:00` : val));
  };

  return (
    <div className="flex flex-wrap items-center justify-end gap-1">
      <div className="flex h-8 w-fit items-center gap-1 rounded-lg border bg-transparent px-2 py-0">
        <Popover open={open} onOpenChange={setOpen}>
          <PopoverTrigger asChild>
            <Button
              variant="ghost"
              size="sm"
              className="h-8 justify-start gap-1 px-0 font-mono font-normal"
              disabled={disabled}
              aria-label="月卡到期日"
            >
              <CalendarIcon className="size-4" />
              {display || "选择日期"}
            </Button>
          </PopoverTrigger>
          <PopoverContent className="w-auto overflow-hidden p-0" align="start">
            <Calendar
              mode="single"
              selected={parsed?.day}
              defaultMonth={parsed?.day ?? new Date()}
              captionLayout="label"
              onSelect={handleDate}
            />
          </PopoverContent>
        </Popover>
        <FormInput
          type="time"
          step="1"
          value={localTime}
          onChange={handleTime}
          className="font-mono"
          childClassName="h-8 border-none !p-0 !bg-transparent shadow-none"
        />
      </div>
      {value ? (
        <Button variant="ghost" size="sm" className="h-8 px-2" disabled={disabled} onClick={() => onChange("")}>
          清空
        </Button>
      ) : null}
    </div>
  );
}

/** 月卡到期时间点 + 计划时间：自定义字段渲染 */
export const scheduledSettingsCustomFields: Record<string, PluginCustomField> = {
  "$.month_card_expiry": ({ label, description, value, onChange, disabled }) => (
    <ConfigurationRow label={label} description={description}>
      <MonthCardExpiryPicker
        value={typeof value === "string" ? value : ""}
        onChange={(next) => onChange(next)}
        disabled={disabled}
      />
    </ConfigurationRow>
  ),
  "$.pending_plan_at": ({ label, description, value, onChange, disabled }) => {
    const raw = typeof value === "string" ? value : "";
    const ms = raw ? new Date(raw).getTime() : Number.NaN;
    const current = Number.isFinite(ms) ? ms : null;
    return (
      <ConfigurationRow label={label} description={description}>
        <div className="flex items-center gap-2">
          <DateTimePicker
            value={current}
            onChange={(ts) => onChange(ts === null ? "" : new Date(ts).toISOString())}
          />
          {raw ? (
            <Button variant="ghost" size="sm" onClick={() => onChange("")}>
              清空
            </Button>
          ) : null}
        </div>
      </ConfigurationRow>
    );
  },
};
