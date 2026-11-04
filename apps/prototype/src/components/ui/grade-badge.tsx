import type { Grade } from "@/lib/projection";
import { cn } from "@/lib/utils";

const tone: Record<Grade, string> = {
  A: "bg-pass-wash text-pass",
  B: "bg-glacier-wash text-glacier",
  C: "bg-attention-wash text-attention",
  D: "bg-fail-wash text-fail",
  // By screen coordinates: the worst, so it's the one grade drawn solid.
  F: "bg-fail text-canvas",
};

/** `SelectorGradeBadge`: a selector's grade as a letter in a tinted square. */
export function GradeBadge({ grade, title }: { grade: Grade; title?: string }) {
  return (
    <span
      role="img"
      aria-label={`Selector grade ${grade}`}
      title={title}
      className={cn(
        "inline-grid size-5 shrink-0 place-items-center rounded-badge font-mono text-caption font-semibold",
        tone[grade],
      )}
    >
      {grade}
    </span>
  );
}
