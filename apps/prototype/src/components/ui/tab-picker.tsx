import { cn } from "@/lib/utils";

/** `TabPicker`: tabs as a flat segmented control, the selected one raised with a strong hairline. */
export function TabPicker<Value extends string>({
  selection,
  tabs,
  onSelect,
}: {
  selection: Value;
  tabs: { value: Value; title: string }[];
  onSelect: (value: Value) => void;
}) {
  return (
    <div
      role="tablist"
      className="inline-flex gap-xxs rounded-group border border-hairline bg-surface p-xxs"
    >
      {tabs.map((tab) => (
        <button
          key={tab.value}
          type="button"
          role="tab"
          aria-selected={tab.value === selection}
          onClick={() => onSelect(tab.value)}
          className={cn(
            "rounded-control border px-md py-xs text-callout",
            tab.value === selection
              ? "border-hairline-strong bg-raised text-ink"
              : "border-transparent text-ink-muted",
          )}
        >
          {tab.title}
        </button>
      ))}
    </div>
  );
}
