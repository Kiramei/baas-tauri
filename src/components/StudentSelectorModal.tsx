import React, { useDeferredValue, useMemo, useRef, useState } from "react";
import { Dialog, DialogPanel, DialogTitle } from "@headlessui/react";
import { X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { SearchInput } from "@/components/ui/SearchInput";

type Student = {
  CN_name: string;
  Global_name: string;
  JP_name: string;
  CN_implementation: boolean;
  Global_implementation: boolean;
  JP_implementation: boolean;
};

type Props = {
  isOpen: boolean;
  onClose: () => void;
  allStudents: Student[] | string[];
  selected: string[];
  onChange: (list: string[]) => void;
  lang?: string;
  allowCustomNames?: boolean;
};

/** Renders the student selector modal component. */
const StudentSelectorModal: React.FC<Props> = ({
  isOpen,
  onClose,
  allStudents,
  selected,
  onChange,
  lang = "JP",
  allowCustomNames = false,
}) => {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const searchInput = useRef<HTMLInputElement>(null);

  const names = useMemo(() => {
    const nameKey = lang === "CN" ? "CN_name" : lang === "Global" ? "Global_name" : "JP_name";
    const catalog = allStudents.map((student) =>
      typeof student === "string" ? student : student[nameKey]
    );
    return allowCustomNames ? Array.from(new Set([...catalog, ...selected])) : catalog;
  }, [allStudents, allowCustomNames, lang, selected]);

  const filtered = useMemo(() => {
    const search = (allowCustomNames ? deferredQuery.trim() : deferredQuery).toLowerCase();
    return names.filter((name) => name.toLowerCase().includes(search));
  }, [allowCustomNames, deferredQuery, names]);

  const customName = query.trim();
  const normalizedName = customName.toLowerCase();
  const canAddCustomName =
    allowCustomNames &&
    customName !== "" &&
    !names.some((name) => name.toLowerCase() === normalizedName);

  const addCustomName = () => {
    if (!canAddCustomName) return;
    onChange([...selected, customName]);
    setQuery("");
    searchInput.current?.focus();
  };

  const toggleStudent = (name: string) => {
    if (selected.includes(name)) {
      onChange(selected.filter((n) => n !== name));
    } else {
      onChange([...selected, name]);
    }
  };

  return (
    <Dialog open={isOpen} onClose={onClose} className="relative z-[1200]">
      <div data-modal-backdrop="" className="fixed inset-0 bg-black/40" aria-hidden="true" />
      <div
        data-modal-backdrop=""
        className="fixed inset-0 flex items-center justify-center p-4"
        style={{ paddingTop: "calc(var(--window-titlebar-height, 0px) + 1rem)" }}
      >
        <DialogPanel
          className="modal-surface w-full max-w-3xl overflow-y-auto overscroll-contain"
          style={{ maxHeight: "calc(100dvh - var(--window-titlebar-height, 0px) - 2rem)" }}
        >
          <div className="modal-header">
            <DialogTitle className="modal-title">{t("artifact.selectStudent")}</DialogTitle>
            <button onClick={onClose} aria-label={t("common.close")} className="modal-close">
              <X className="size-4" />
            </button>
          </div>

          <SearchInput
            ref={searchInput}
            placeholder={allowCustomNames ? t("student.searchOrEnterName") : t("student.search")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing && canAddCustomName) {
                event.preventDefault();
                addCustomName();
              }
            }}
            containerClassName="mb-4"
          />

          {canAddCustomName && (
            <button
              type="button"
              onClick={addCustomName}
              className="mb-4 max-w-full rounded-lg border border-input px-3 py-1.5 text-left text-sm [overflow-wrap:anywhere] hover:bg-secondary focus-visible:outline-ring"
            >
              {t("student.addCustomName", { name: customName })}
            </button>
          )}

          <div className="flex flex-wrap gap-2 max-h-96 overflow-y-auto">
            {filtered.map((name) => {
              const active = selected.includes(name);
              return (
                <button
                  key={name}
                  type="button"
                  aria-pressed={active}
                  onClick={() => toggleStudent(name)}
                  className={`max-w-full px-3 py-1 rounded-full text-sm border transition [overflow-wrap:anywhere] ${
                    active
                      ? "bg-primary text-primary-foreground border-primary"
                      : "bg-transparent text-foreground border-input hover:bg-secondary"
                  }`}
                >
                  {name}
                </button>
              );
            })}
          </div>
        </DialogPanel>
      </div>
    </Dialog>
  );
};

export default StudentSelectorModal;
