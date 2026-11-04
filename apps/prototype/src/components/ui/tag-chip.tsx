import { cn } from "@/lib/utils";

/** `TagChip`: a flow's tag, quiet unless it's the table's filter. */
export function TagChip({ tag, isSelected = false }: { tag: string; isSelected?: boolean }) {
  return (
    <span
      className={cn(
        "rounded-badge px-sm py-xxs text-caption whitespace-nowrap",
        isSelected ? "bg-glacier text-canvas" : "bg-raised text-ink-muted",
      )}
    >
      {tag}
    </span>
  );
}
