import * as React from "react";
import { Calendar as CalendarIcon } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { Calendar } from "@/components/ui/Calendar";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/Popover";
import { ConfigurationRow } from "@/components/configuration/ConfigurationControls";
import { DateTimePicker } from "@/components/DateTimePicker";
import type { PluginCustomField } from "@/components/plugins/PluginSchemaForm";

const pad = (n: number) => String(n).padStart(2, "0");

const parseDay = (value: string | undefined): Date | undefined => {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec((value ?? "").trim());
  if (!m) return undefined;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  return Number.isNaN(d.getTime()) ? undefined : d;
};

const toDayString = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** 月卡到期日：日历选日期（YYYY-MM-DD），可清空 */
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
  const selected = parseDay(value);
  return (
    <div className="flex items-center gap-2">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>
          <Button
            variant="outline"
            size="sm"
            className="h-9 w-44 justify-start gap-2 font-normal"
            disabled={disabled}
            aria-label="月卡到期日"
          >
            <CalendarIcon className="size-4" />
            {value ? value : "选择日期"}
          </Button>
        </PopoverTrigger>
        <PopoverContent className="w-auto overflow-hidden p-0" align="start">
          <Calendar
            mode="single"
            selected={selected}
            defaultMonth={selected ?? new Date()}
            captionLayout="label"
            onSelect={(day) => {
              if (!day) return;
              onChange(toDayString(day));
              setOpen(false);
            }}
          />
        </PopoverContent>
      </Popover>
      {value ? (
        <Button
          variant="ghost"
          size="sm"
          disabled={disabled}
          onClick={() => onChange("")}
        >
          清空
        </Button>
      ) : null}
    </div>
  );
}

/** 排定时间：日期时间选择器（本机时区，保存为带时区的 ISO），可清空 */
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
  "$.pending_plan_at": ({ label, description, value, onChange }) => {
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
