import { StatusBadge } from "@/components/ui/status";
import type { FlowFile } from "@/lib/projection";

/** `LastResultCell`: when a flow last ran and how it ended; "Never run" before that. */
export function LastResult({ result }: { result: FlowFile["lastResult"] }) {
  if (!result) return <span className="text-callout text-ink-subtle">Never run</span>;
  return (
    <span className="flex min-w-0 items-center gap-sm">
      <StatusBadge tone={result.tone}>{result.title}</StatusBadge>
      <span className="truncate text-caption text-ink-subtle">{result.finished}</span>
    </span>
  );
}
