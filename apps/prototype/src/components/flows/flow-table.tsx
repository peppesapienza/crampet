"use client";

import { Folder } from "lucide-react";
import Link from "next/link";
import { useState } from "react";

import { LastResult } from "@/components/flows/last-result";
import { Button } from "@/components/ui/button";
import { GradeBadge } from "@/components/ui/grade-badge";
import { Page, PageHeader } from "@/components/ui/page";
import { TagChip } from "@/components/ui/tag-chip";
import type { FlowFile } from "@/lib/projection";

/** The app's `FlowColumns`: every column but Flow has a fixed width. */
const columns = "grid grid-cols-[1fr_150px_44px_64px_168px_64px] items-center gap-md px-md py-sm";

/** Whether the flow, its id or its tags hold every word of the search, as `FlowRow.matches`. */
function matches(flow: FlowFile, search: string) {
  const haystack = [flow.id, flow.name, flow.intent, ...flow.tags].join("\n").toLowerCase();
  return search
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((word) => haystack.includes(word));
}

/** `FlowTable`: the flows, one per row, filtered by a search and a tag. */
export function FlowTable({ flows }: { flows: FlowFile[] }) {
  const [search, setSearch] = useState("");
  const [tag, setTag] = useState<string>();
  const tags = [...new Set(flows.flatMap((flow) => flow.tags))].sort();
  const visible = flows.filter(
    (flow) => (tag === undefined || flow.tags.includes(tag)) && matches(flow, search),
  );
  return (
    <Page>
      <PageHeader
        title="Flows"
        subtitle=".crampet/flows · read fresh from disk on every visit"
        actions={
          <Button kind="secondary">
            <Folder /> Reveal in Finder
          </Button>
        }
      />
      {flows.length === 0 ? (
        <p className="text-callout text-ink-subtle">
          No flows yet. Describe a journey in New Flow, or add a .flow.yaml to .crampet/flows.
        </p>
      ) : (
        <>
          <div className="flex items-center gap-sm">
            <input
              type="search"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="Search flows"
              className="h-[30px] w-full max-w-[240px] rounded-control border border-hairline-strong bg-canvas px-md text-body text-ink outline-none placeholder:text-ink-subtle focus:border-glacier focus:ring-3 focus:ring-glacier-wash"
            />
            {tags.map((name) => (
              <button
                key={name}
                type="button"
                aria-pressed={tag === name}
                onClick={() => setTag(tag === name ? undefined : name)}
              >
                <TagChip tag={name} isSelected={tag === name} />
              </button>
            ))}
            <span className="ml-auto text-caption text-ink-subtle tabular-nums">
              {visible.length} of {flows.length}
            </span>
          </div>
          {visible.length === 0 ? (
            <p className="text-callout text-ink-subtle">No flows match “{search}”.</p>
          ) : (
            <section className="overflow-hidden rounded-panel border border-hairline bg-surface">
              <div className={`${columns} text-caption font-medium text-ink-subtle`}>
                <span>Flow</span>
                <span>Tags</span>
                <span className="text-right">Steps</span>
                <span>Selectors</span>
                <span>Last Run</span>
                <span className="text-right">Duration</span>
              </div>
              {visible.map((flow) => (
                <Link
                  key={flow.id}
                  href={`/flows/${flow.id}`}
                  className={`${columns} border-t border-hairline text-ink hover:bg-raised`}
                >
                  <span className="flex min-w-0 flex-col gap-xxs">
                    <span className="truncate font-medium">{flow.name}</span>
                    <span className="truncate font-mono text-callout text-ink-subtle">
                      {flow.id}
                    </span>
                  </span>
                  <span className="flex gap-xs overflow-hidden">
                    {flow.tags.map((name) => (
                      <TagChip key={name} tag={name} />
                    ))}
                  </span>
                  <span className="text-right tabular-nums">{flow.steps.length}</span>
                  <span>
                    {flow.grade ? (
                      <GradeBadge grade={flow.grade} title="The weakest selector in this flow" />
                    ) : (
                      <span className="text-ink-subtle">–</span>
                    )}
                  </span>
                  <LastResult result={flow.lastResult} />
                  <span className="text-right font-mono text-callout text-ink-subtle">
                    {flow.lastResult?.duration}
                  </span>
                </Link>
              ))}
            </section>
          )}
        </>
      )}
    </Page>
  );
}
