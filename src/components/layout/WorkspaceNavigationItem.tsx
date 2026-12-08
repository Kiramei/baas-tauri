import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

export function WorkspaceNavigationItem({
  icon: Icon,
  label,
  active,
  disabled,
  action,
  onClick,
}: {
  icon: LucideIcon;
  label: string;
  active: boolean;
  disabled?: boolean;
  action?: ReactNode;
  onClick: () => void;
}) {
  const background = active ? "bg-sidebar-accent" : disabled ? "" : "hover:bg-sidebar-accent/70";
  const button = (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      disabled={disabled}
      onClick={onClick}
      className={`flex h-8 min-w-0 items-center gap-2 rounded-lg px-2.5 text-left text-sm font-medium text-foreground outline-none transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/40 disabled:opacity-40 ${action ? "flex-1" : `w-full ${background}`}`}
    >
      <Icon size={16} strokeWidth={1.5} className="shrink-0" aria-hidden="true" />
      <span className="min-w-0 truncate" title={label}>
        {label}
      </span>
    </button>
  );
  return action ? (
    <div className={`flex min-w-0 items-center rounded-lg transition-colors ${background}`}>
      {button}
      {action}
    </div>
  ) : (
    button
  );
}
