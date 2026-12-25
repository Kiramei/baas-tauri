import { Check } from "lucide-react";
import type { ConfigurationSection } from "@/shared/ConfigurationSections";

export function LegacyCategoryCard({
  id,
  image,
  label,
  active,
  disabled,
  onSelect,
}: {
  id: ConfigurationSection;
  image: string;
  label: string;
  active: boolean;
  disabled: boolean;
  onSelect: (id: ConfigurationSection) => void;
}) {
  return (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      title={label}
      disabled={disabled}
      onClick={() => onSelect(id)}
      className="relative flex min-w-0 snap-start flex-col items-center overflow-hidden rounded-lg bg-sidebar-accent/70 text-foreground outline-none ring-offset-1 ring-offset-background hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-40 aria-[current=page]:bg-primary aria-[current=page]:text-primary-foreground aria-[current=page]:ring-2 aria-[current=page]:ring-primary"
    >
      <img
        alt=""
        src={image}
        className="aspect-video w-full object-cover"
        draggable={false}
        loading="lazy"
      />
      {active && (
        <span
          aria-hidden="true"
          className="absolute right-1 top-1 grid size-4 place-items-center rounded-full bg-primary text-primary-foreground ring-1 ring-white"
        >
          <Check size={12} strokeWidth={3} />
        </span>
      )}
      <span className="my-auto w-full px-1 py-1.5 text-center text-xs font-medium leading-4">
        <span className="line-clamp-2 wrap-anywhere">{label}</span>
      </span>
    </button>
  );
}
