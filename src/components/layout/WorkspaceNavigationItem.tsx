import type { LucideIcon } from "lucide-react";

export function WorkspaceNavigationItem({
  icon: Icon,
  label,
  active,
  disabled,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  active: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      disabled={disabled}
      onClick={onClick}
      className={`flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-left text-sm font-medium text-foreground outline-none transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/40 disabled:opacity-40 ${active ? "bg-sidebar-accent" : "enabled:hover:bg-sidebar-accent/70"}`}
    >
      <Icon size={16} strokeWidth={1.5} className="shrink-0" aria-hidden="true" />
      <span className="min-w-0 truncate" title={label}>
        {label}
      </span>
    </button>
  );
}
