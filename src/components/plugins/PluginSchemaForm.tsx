import { useCallback, useEffect, useId, useRef } from "react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/Button";
import {
  ConfigurationInput,
  ConfigurationRow,
  ConfigurationSelect,
  ConfigurationToggle,
} from "@/components/configuration/ConfigurationControls";
import { dateTimeInput, dateTimeIso, jsonRecord } from "@/shared/PluginTools";
import {
  pluginDefaults,
  pluginJsonEqual,
  pluginText,
  type JsonValue,
  type PluginSchema,
} from "@/shared/Plugins";

interface RecordRows {
  addLabel?: string;
  rowLabels?: readonly string[];
}

export type PluginCustomFieldArgs = {
  value: JsonValue | undefined;
  onChange: (value: JsonValue | undefined) => void;
  label: string;
  description?: string;
  disabled?: boolean;
  required?: boolean;
};

export type PluginCustomField = (args: PluginCustomFieldArgs) => ReactNode;

interface FieldProps {
  schema: PluginSchema;
  value: JsonValue | undefined;
  onChange: (value: JsonValue | undefined) => void;
  path: string;
  label: string;
  required?: boolean;
  disabled?: boolean;
  inputLabel?: string;
  records?: Record<string, RecordRows>;
  formatEnum?: (value: JsonValue) => string | undefined;
  customFields?: Record<string, PluginCustomField>;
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
  records,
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
  const presentation = records?.[path];
  const columns = Object.entries(itemSchema.properties ?? {});
  const compact =
    presentation &&
    itemSchema.type === "object" &&
    !itemSchema.description &&
    columns.length > 0 &&
    columns.length <= 4 &&
    columns.every(
      ([, field]) =>
        (field.type === "string" || field.type === "number" || field.type === "integer") &&
        !field.description &&
        !field.format
    );
  const add = () => onChange([...values, pluginArrayEntryDefault(itemSchema)]);
  if (compact) {
    const showRowName = Boolean(presentation.rowLabels);
    const showRemove = minimum < maximum || values.length > minimum;
    const gridStyle = {
      gridTemplateColumns: [
        showRowName && "1.25rem",
        columns
          .map(([, field]) => (field.type === "string" ? "minmax(0, 2fr)" : "minmax(0, 1fr)"))
          .join(" "),
        showRemove && "2rem",
      ]
        .filter(Boolean)
        .join(" "),
    };
    const someOptional = columns.some(([key]) => !itemSchema.required?.includes(key));
    const columnLabel = (key: string, field: PluginSchema) =>
      `${pluginText(field.title, i18n.language) || key}${someOptional && itemSchema.required?.includes(key) ? " *" : ""}`;
    return (
      <fieldset
        disabled={disabled}
        aria-describedby={schema.description ? `${id}-hint` : undefined}
        className="plugin-fieldset plugin-records"
      >
        <legend className="settings-label">{label}</legend>
        <div className="min-w-0">
          {schema.description && (
            <p id={`${id}-hint`} className="text-xs text-muted-foreground">
              {pluginText(schema.description, i18n.language)}
            </p>
          )}
          {values.length > 0 && (
            <div
              className="plugin-record-row plugin-record-heading"
              style={gridStyle}
              aria-hidden="true"
            >
              {showRowName && <span />}
              {columns.map(([key, field]) => (
                <span key={key}>{columnLabel(key, field)}</span>
              ))}
            </div>
          )}
          {values.map((entry, index) => {
            const rowName =
              presentation.rowLabels?.[index] ?? t("plugins.entryLabel", { index: index + 1 });
            const row = jsonRecord(entry);
            return (
              <div
                className="plugin-record-row"
                style={gridStyle}
                key={index}
                role="group"
                aria-label={rowName}
              >
                {showRowName && <span className="settings-label self-center">{rowName}</span>}
                {columns.map(([key, field]) => {
                  const name = columnLabel(key, field);
                  return (
                    <div className="plugin-record-cell" key={key}>
                      <span className="plugin-record-label" aria-hidden="true">
                        {name}
                      </span>
                      <SchemaField
                        schema={field}
                        value={row[key]}
                        path={`${path}[${index}].${key}`}
                        label={key}
                        inputLabel={`${rowName} · ${name}`}
                        required={itemSchema.required?.includes(key)}
                        disabled={disabled}
                        formatEnum={formatEnum}
                        onInvalid={trackInvalid}
                        onChange={(next) => {
                          const updated = { ...row };
                          if (next === undefined) delete updated[key];
                          else updated[key] = next;
                          onChange(values.map((item, i) => (i === index ? updated : item)));
                        }}
                      />
                    </div>
                  );
                })}
                {showRemove && (
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="text-muted-foreground hover:text-destructive"
                    aria-label={t("plugins.removeEntry", { index: index + 1 })}
                    disabled={disabled || values.length <= minimum}
                    onClick={() => {
                      clearInvalid();
                      onChange(values.filter((_, i) => i !== index));
                    }}
                  >
                    <Trash2 aria-hidden="true" />
                  </Button>
                )}
              </div>
            );
          })}
          {values.length < maximum && (
            <button
              type="button"
              className="configuration-action mt-2"
              onClick={add}
              disabled={disabled}
            >
              <Plus size={14} aria-hidden="true" />
              {presentation.addLabel ?? t("plugins.addEntry")}
            </button>
          )}
        </div>
      </fieldset>
    );
  }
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
          onClick={add}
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
  const {
    schema,
    value,
    onChange,
    path,
    label,
    required,
    disabled,
    onInvalid,
    formatEnum,
    inputLabel,
    records,
    customFields,
  } = props;
  const { t, i18n } = useTranslation();
  const fieldLabel = `${pluginText(schema.title, i18n.language) || label}${required ? " *" : ""}`;
  const description = pluginText(schema.description, i18n.language) || undefined;
  const customField = customFields?.[path];
  if (customField)
    return (
      <>{customField({ value, onChange, label: fieldLabel, description, disabled, required })}</>
    );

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
        records={records}
        customFields={customFields}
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
        label={inputLabel ? undefined : fieldLabel}
        ariaLabel={inputLabel}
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
      label={inputLabel ? undefined : fieldLabel}
      aria-label={inputLabel}
      childClassName={inputLabel ? "h-8 text-xs md:text-xs" : undefined}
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
  records,
  customFields,
}: {
  schema: PluginSchema;
  value: JsonValue;
  onChange: (value: JsonValue) => void;
  disabled?: boolean;
  formatEnum?: (value: JsonValue) => string | undefined;
  records?: Record<string, RecordRows>;
  customFields?: Record<string, PluginCustomField>;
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
      records={records}
      customFields={customFields}
      onInvalid={onInvalid}
    />
  );
}
