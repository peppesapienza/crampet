"use client";

import { ChevronRight, Moon, PanelRight, Play, Sparkles, Sun } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";

import { Button } from "@/components/ui/button";
import { KeyHint } from "@/components/ui/key-hint";
import { crumbs } from "@/components/window/routes";
import type { Projection } from "@/lib/projection";

export function Toolbar({
  projection,
  isLight,
  toggleTheme,
  toggleInspector,
}: {
  projection: Projection;
  isLight: boolean;
  toggleTheme: () => void;
  toggleInspector: () => void;
}) {
  const trail = crumbs(usePathname(), projection);
  return (
    <div className="flex items-center gap-sm border-b border-hairline bg-canvas pr-md pl-lg">
      <nav aria-label="Breadcrumbs" className="flex min-w-0 items-center gap-sm text-body">
        {trail.map((crumb, index) => (
          <span key={crumb.href} className="flex min-w-0 items-center gap-sm">
            {index > 0 && <ChevronRight className="size-3 shrink-0 text-ink-subtle" />}
            {index === trail.length - 1 ? (
              <span className="truncate font-semibold text-ink">{crumb.title}</span>
            ) : (
              <Link href={crumb.href} className="truncate text-ink-subtle hover:text-ink">
                {crumb.title}
              </Link>
            )}
          </span>
        ))}
      </nav>
      <span className="flex-1" />
      <Picker label="Env" value="local" />
      <Picker label="Device" value={projection.project.device} />
      <Button kind="secondary" disabled title="Authoring isn't in the app yet (#41)">
        <Sparkles /> New Flow
      </Button>
      <Button kind="primary" title="Run every flow in this environment on this device">
        <Play className="fill-current" /> Run <KeyHint keys="⌘R" />
      </Button>
      <Button
        kind="ghost"
        iconOnly
        aria-label="Switch between dark and light"
        onClick={toggleTheme}
      >
        {isLight ? <Moon /> : <Sun />}
      </Button>
      <Button
        kind="ghost"
        iconOnly
        aria-label="Show or hide the inspector (⌥⌘I)"
        onClick={toggleInspector}
      >
        <PanelRight />
      </Button>
    </div>
  );
}

/** The run's environment or device, as the toolbar's pickers show them. */
function Picker({ label, value }: { label: string; value: string }) {
  return (
    <Button kind="secondary" className="font-normal text-ink-muted">
      <span className="text-ink-subtle">{label}</span> {value}
    </Button>
  );
}
