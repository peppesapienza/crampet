import { cn } from "@/lib/utils";

/** `CodeChip`: a selector or a value as a flow file writes it, in a quiet code pill. */
export function CodeChip({ text, isValue = false }: { text: string; isValue?: boolean }) {
  return (
    <span
      title={text}
      className={cn(
        "max-w-full truncate rounded-badge border border-hairline bg-canvas px-sm font-mono text-callout",
        isValue ? "text-glacier" : "text-ink-muted",
      )}
    >
      {text}
    </span>
  );
}
