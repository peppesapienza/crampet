import type * as React from "react";

import type { Tone } from "@/lib/projection";
import { cn } from "@/lib/utils";

const text: Record<Tone, string> = {
  neutral: "text-ink-subtle",
  running: "text-running",
  pass: "text-pass",
  fail: "text-fail",
  attention: "text-attention",
  agent: "text-glacier",
};

const fill: Record<Tone, string> = {
  neutral: "bg-ink-subtle",
  running: "bg-running",
  pass: "bg-pass",
  fail: "bg-fail",
  attention: "bg-attention",
  agent: "bg-glacier",
};

const wash: Record<Tone, string> = {
  neutral: "border-hairline-strong",
  running: "bg-running-wash",
  pass: "bg-pass-wash",
  fail: "bg-fail-wash",
  attention: "bg-attention-wash",
  agent: "bg-glacier-wash",
};

/** `StatusDot`: running and needs-input change on their own, so only they pulse. */
export function StatusDot({ tone, className }: { tone: Tone; className?: string }) {
  const pulses = tone === "running" || tone === "attention";
  return (
    <span aria-hidden className={cn("relative inline-block size-2 shrink-0", className)}>
      {pulses && (
        <span
          className={cn(
            "absolute inset-0 rounded-full motion-safe:animate-[pulse-ring_1.6s_ease-out_infinite]",
            fill[tone],
          )}
        />
      )}
      <span className={cn("absolute inset-0 rounded-full", fill[tone])} />
    </span>
  );
}

/**
 * `StatusBadge`: a status in words on its tone's wash; a neutral one is outlined instead. An icon
 * takes the dot's place.
 */
export function StatusBadge({
  tone,
  icon,
  children,
}: {
  tone: Tone;
  icon?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center gap-xs whitespace-nowrap rounded-badge px-sm text-caption font-medium",
        tone === "neutral"
          ? "border border-hairline-strong text-ink-muted"
          : [text[tone], wash[tone]],
      )}
    >
      {icon ?? <StatusDot tone={tone} />}
      {children}
    </span>
  );
}
