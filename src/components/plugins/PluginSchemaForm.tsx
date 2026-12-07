import { useCallback, useEffect, useId, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/Button";
import {
  ConfigurationInput,
  ConfigurationRow,
  ConfigurationSelect,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { dateTimeInput, dateTimeIso } from "@/shared/PluginTools";
import {
  pluginDefaults,
  pluginJsonEqual,
  pluginText,
  type JsonValue,
  type PluginSchema,
} from "@/shared/Plugins";

interface FieldProps {
  schema: PluginSchema;
  value: JsonValue | undefined;
  onChange: (value: JsonValue | undefined) => void;
  path: string;
  label: string;
  required?: boolean;
  disabled?: boolean;
  formatEnum?: (value: JsonValue) => string | undefined;
  onInvalid: (path: string, invalid: boolean) => void;
}

/** Fresh values for repeatable rows, including the minimum rows of nested lists. */
export function pluginArrayEntryDefault(schema: PluginSchema): JsonValue {
  if (schema.default !== undefined || schema.enum?.length) return pluginDefaults(schema);
  if (schema.type === "array")
    return Array.from({ length: schema.minItems ?? 0 }, () =>
      pluginArrayEntryDefault(schema.items ?? { type: "string" })
    );
  const value = pluginDefaults(schema);
  if (schema.type === "object" && value && !Array.isArray(value) && typeof value === "object")
    return Object.fromEntries(
      Object.keys(value).map((key) => [key, pluginArrayEntryDefault(schema.properties![key])])
    );
  return value;
}

function ArrayField({
  schema,
  value,
  onChange,
  path,
  label,
  disabled,
  onInvalid,
  formatEnum,
}: FieldProps) {
  const { t, i18n } = useTranslation();
  const id = useId();
  const values = Array.isArray(value) ? value : [];
  const itemSchema = schema.items ?? { type: "string" };
  const invalidPaths = useRef(new Set<string>());
  const clearInvalid = useCallback(() => {
    for (const invalidPath of invalidPaths.current) onInvalid(invalidPath, false);
    invalidPaths.current.clear();
  }, [onInvalid]);
  const trackInvalid = useCallback(
    (childPath: string, invalid: boolean) => {
      if (invalid) invalidPaths.current.add(childPath);
      else invalidPaths.current.delete(childPath);
      onInvalid(childPath, invalid);
    },
    [onInvalid]
  );
  useEffect(() => clearInvalid, [clearInvalid]);
  const minimum = schema.minItems ?? 0;
  const maximum = schema.maxItems ?? 256;
  return (
    <fieldset
      disabled={disabled}
      aria-describedby={schema.description ? `${id}-hint` : undefined}
      className="plugin-fieldset"
    >
      <legend className="settings-label">{label}</legend>
      {schema.description && (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {pluginText(schema.description, i18n.language)}
        </p>
      )}
      {!values.length && <p className="text-xs text-muted-foreground">{t("plugins.emptyArray")}</p>}
      <div className="min-w-0 space-y-3">
        {values.map((entry, index) => (
          <div key={index} className="plugin-array-entry min-w-0">
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
              <span className="settings-label">
                {t("plugins.entryLabel", { index: index + 1 })}
              </span>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                disabled={disabled || values.length <= minimum}
                aria-label={t("plugins.removeEntry", { index: index + 1 })}
                onClick={() => {
                  // Indices become new field paths after deletion. Clear old
                  // draft validation before changing the list's structure.
                  clearInvalid();
                  onChange(values.filter((_, row) => row !== index));
                }}
              >
                {t("common.delete")}
              </Button>
            </div>
            <SchemaField
              schema={itemSchema}
              value={entry}
              path={`${path}[${index}]`}
              label={t("plugins.entryLabel", { index: index + 1 })}
              required
              disabled={disabled}
              formatEnum={formatEnum}
              onInvalid={trackInvalid}
              onChange={(next) =>
                onChange(values.map((item, row) => (row === index ? (next ?? null) : item)))
              }
            />
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={disabled || values.length >= maximum}
          onClick={() => onChange([...values, pluginArrayEntryDefault(itemSchema)])}
        >
          {t("plugins.addEntry")}
        </Button>
        <span className="text-xs tabular-nums text-muted-foreground">
          {t("plugins.arrayLimit", { count: values.length, maximum })}
        </span>
      </div>
    </fieldset>
  );
}

function SchemaField(props: FieldProps) {
  const { schema, value, onChange, path, label, required, disabled, onInvalid, formatEnum } = props;
  const { t, i18n } = useTranslation();
  const fieldLabel = `${pluginText(schema.title, i18n.language) || label}${required ? " *" : ""}`;
  const description = pluginText(schema.description, i18n.language) || undefined;

  if (schema.type === "object") {
    const values = value && typeof value === "object" && !Array.isArray(value) ? value : {};
    const fields = Object.entries(schema.properties ?? {}).map(([key, child]) => (
      <SchemaField
        key={key}
        schema={child}
        value={values[key]}
        path={`${path}.${key}`}
        label={key}
        required={schema.required?.includes(key)}
        disabled={disabled}
        formatEnum={formatEnum}
        onInvalid={onInvalid}
        onChange={(next) => {
          const object = { ...values };
          if (next === undefined) delete object[key];
          else object[key] = next;
          onChange(object);
        }}
      />
    ));
    if (path === "$")
      return (
        <>
          {description && <p className="settings-block settings-description">{description}</p>}
          {fields}
        </>
      );
    return (
      <fieldset disabled={disabled} className="plugin-fieldset">
        <legend className="settings-label">{fieldLabel}</legend>
        {description && <p className="settings-description">{description}</p>}
        {fields}
      </fieldset>
    );
  }
  if (schema.type === "array") return <ArrayField {...props} label={fieldLabel} />;
  if (schema.enum) {
    const choices = schema.enum;
    const index = choices.findIndex((item) => pluginJsonEqual(item, value));
    const options = choices.map((item, index) => ({
      value: String(index),
      label: formatEnum?.(item) ?? (typeof item === "string" ? item : JSON.stringify(item)),
    }));
    if (!required) options.unshift({ value: "unset", label: t("common.choose") });
    return (
      <ConfigurationSelect
        label={fieldLabel}
        description={description}
        value={index < 0 ? "" : String(index)}
        placeholder={t("common.choose")}
        options={options}
        disabled={disabled}
        onChange={(choice) =>
          onChange(choice === "unset" ? undefined : structuredClone(choices[Number(choice)]))
        }
      />
    );
  }
  if (schema.type === "boolean")
    return (
      <ConfigurationToggle
        label={fieldLabel}
        description={description}
        checked={value === true}
        disabled={disabled}
        onChange={onChange}
      />
    );
  if (schema.type === "null")
    return (
      <ConfigurationRow label={fieldLabel} description={description}>
        <span className="text-sm text-muted-foreground">null</span>
      </ConfigurationRow>
    );
  const dateTime = schema.format === "date-time";
  const numeric = schema.type === "number" || schema.type === "integer";
  return (
    <ConfigurationInput
      label={fieldLabel}
      description={
        dateTime ? [description, t("plugins.dateTimeHint")].filter(Boolean).join(" ") : description
      }
      className={dateTime ? "configuration-row-responsive" : undefined}
      type={dateTime ? "datetime-local" : numeric ? "number" : "text"}
      value={
        dateTime
          ? dateTimeInput(value)
          : typeof value === "string" || typeof value === "number"
            ? value
            : ""
      }
      disabled={disabled}
      min={schema.minimum}
      max={schema.maximum}
      step={dateTime ? 60 : schema.type === "integer" ? 1 : "any"}
      onChange={(event) => {
        const text = event.target.value;
        if (dateTime) {
          const iso = text ? dateTimeIso(text) : "";
          onInvalid(path, iso === undefined);
          if (iso !== undefined) onChange(iso);
        } else {
          onChange(numeric ? (text ? Number(text) : undefined) : text);
        }
      }}
    />
  );
}

/** Host-rendered controls only: plugin metadata can never provide HTML or executable UI. */
export default function PluginSchemaForm({
  schema,
  value,
  onChange,
  disabled,
  onInvalid,
  formatEnum,
}: {
  schema: PluginSchema;
  value: JsonValue;
  onChange: (value: JsonValue) => void;
  disabled?: boolean;
  formatEnum?: (value: JsonValue) => string | undefined;
  onInvalid: (path: string, invalid: boolean) => void;
}) {
  const { t } = useTranslation();
  if (schema.type === "object" && !Object.keys(schema.properties ?? {}).length)
    return <p className="settings-block settings-description">{t("plugins.noFields")}</p>;
  return (
    <SchemaField
      schema={schema}
      value={value}
      path="$"
      label={t("plugins.values")}
      disabled={disabled}
      onChange={(next) => onChange(next ?? pluginDefaults(schema))}
      formatEnum={formatEnum}
      onInvalid={onInvalid}
    />
  );
}
