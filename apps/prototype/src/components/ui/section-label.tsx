import type * as React from "react";

/** `SectionLabel`: the uppercase caption over a group, in the sidebar and the inspector alike. */
export function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <h3 className="text-caption font-medium tracking-[0.7px] text-ink-subtle uppercase">
      {children}
    </h3>
  );
}
