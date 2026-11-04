"use client";

import { Plus, Search, Settings, Smartphone, Sparkles } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";

import { Button } from "@/components/ui/button";
import { KeyHint } from "@/components/ui/key-hint";
import { SectionLabel } from "@/components/ui/section-label";
import { StatusDot } from "@/components/ui/status";
import { isAt, normalized, places, sessionHref } from "@/components/window/routes";
import type { Projection } from "@/lib/projection";
import { cn } from "@/lib/utils";

/** The sidebar lists this many; the rest are on the Runs page, as in the app. */
const sessionLimit = 6;

export function Sidebar({ projection: { project, sessions } }: { projection: Projection }) {
  const path = normalized(usePathname());
  return (
    <aside className="flex min-h-0 flex-col border-r border-hairline bg-sidebar">
      <div aria-hidden className="flex gap-sm px-lg pt-lg pb-sm">
        {["bg-[#ff5f57]", "bg-[#febc2e]", "bg-[#28c840]"].map((light) => (
          <i key={light} className={cn("block size-3 rounded-full", light)} />
        ))}
      </div>
      <nav className="flex min-h-0 flex-1 flex-col gap-px overflow-y-auto px-sm pb-sm">
        <CheckoutHeader project={project} />
        <button
          type="button"
          disabled
          title="The command palette is coming"
          className="mb-sm flex min-h-[30px] w-full items-center gap-sm rounded-control border border-hairline bg-canvas px-sm text-callout text-ink-subtle"
        >
          <Search className="size-3" />
          <span className="flex-1 truncate text-left">Search or run a command</span>
          <KeyHint keys="⌘K" />
        </button>
        {places.map((place) => (
          <Row key={place.href} href={place.href} isSelected={isAt(place.href, path)}>
            <place.icon className="size-4 shrink-0" />
            <span className="flex-1 truncate text-left">{place.title}</span>
            {place.count && project[place.count] > 0 && (
              <span className="text-caption text-ink-subtle tabular-nums">
                {project[place.count]}
              </span>
            )}
          </Row>
        ))}
        <SidebarSectionLabel>Settings</SidebarSectionLabel>
        <Row href="/agents" isSelected={path === "/agents"}>
          <Sparkles className="size-4 shrink-0" />
          <span className="flex-1 text-left">Agents</span>
        </Row>
        <Row href="/agents/claude-code" isSelected={path === "/agents/claude-code"}>
          <span className="flex items-center gap-sm pl-lg text-callout">
            <span className="flex w-4 justify-center">
              <StatusDot tone="neutral" />
            </span>
            Claude Code
          </span>
          <span className="ml-auto text-caption text-ink-subtle">default</span>
        </Row>
        <SidebarSectionLabel
          accessory={<Plus aria-label="New Session" className="size-3 text-ink-subtle" />}
        >
          Sessions
        </SidebarSectionLabel>
        {sessions.length === 0 && <p className="px-sm text-callout text-ink-subtle">No sessions</p>}
        {sessions.slice(0, sessionLimit).map((session) => (
          <Row
            key={session.id}
            href={sessionHref(session)}
            isSelected={path === sessionHref(session)}
            title={new Date(session.startedAt).toUTCString()}
          >
            <span className="flex size-4 shrink-0 items-center justify-center self-start">
              <StatusDot tone={session.tone} />
            </span>
            <span className="flex min-w-0 flex-1 flex-col gap-px text-left">
              <span className="flex items-center gap-sm">
                <span className="flex-1 truncate text-ink">{session.title}</span>
                <span className="text-caption text-ink-subtle tabular-nums">{session.age}</span>
              </span>
              <span className="truncate text-caption text-ink-subtle">{session.statusLine}</span>
            </span>
          </Row>
        ))}
      </nav>
      <footer className="flex items-center gap-sm border-t border-hairline px-md py-sm">
        <Smartphone className="size-4 shrink-0 text-ink-muted" />
        <span className="flex min-w-0 flex-1 flex-col gap-px text-callout">
          <span className="truncate text-ink-muted">{project.device}</span>
          <span className="truncate text-caption text-ink-subtle">{project.os}</span>
        </span>
        <Button kind="ghost" iconOnly aria-label="Settings" title="Settings (⌘,)">
          <Settings />
        </Button>
      </footer>
    </aside>
  );
}

function CheckoutHeader({ project }: { project: Projection["project"] }) {
  return (
    <div className="flex items-center gap-sm p-sm">
      <span className="grid size-6 shrink-0 place-items-center rounded-control border border-hairline-strong bg-raised text-headline text-glacier">
        {project.name.slice(0, 1).toUpperCase()}
      </span>
      <span className="flex min-w-0 flex-col gap-px">
        <span className="truncate text-headline text-ink">{project.name}</span>
        <span className="truncate font-mono text-caption text-ink-subtle">{project.folder}</span>
      </span>
    </div>
  );
}

/** A sidebar row: muted until hovered, raised with a hairline when selected. */
function Row({
  href,
  isSelected,
  title,
  children,
}: {
  href: string;
  isSelected: boolean;
  title?: string;
  children: React.ReactNode;
}) {
  return (
    <Link
      href={href}
      title={title}
      aria-current={isSelected ? "page" : undefined}
      className={cn(
        "flex min-h-[30px] w-full items-center gap-sm rounded-control border px-sm py-sm text-body",
        isSelected
          ? "border-hairline bg-raised text-ink"
          : "border-transparent text-ink-muted hover:bg-raised hover:text-ink",
      )}
    >
      {children}
    </Link>
  );
}

function SidebarSectionLabel({
  accessory,
  children,
}: {
  accessory?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-sm px-sm pt-lg pb-xs">
      <SectionLabel>{children}</SectionLabel>
      <span className="ml-auto">{accessory}</span>
    </div>
  );
}
