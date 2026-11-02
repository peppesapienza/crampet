import { notFound } from "next/navigation";

import { Page, PageHeader, Panel } from "@/components/ui/page";
import { StatusBadge, StatusDot } from "@/components/ui/status";
import { loadProjection } from "@/lib/projection";

// The export has a page per recorded session and no others.
export const dynamicParams = false;

export function generateStaticParams() {
  return loadProjection().sessions.map((session) => ({ id: session.id }));
}

export default async function SessionPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const session = loadProjection().sessions.find((session) => session.id === id);
  if (!session) notFound();
  // `Run · 5 passed`: the badge says the second half, as the page's title says what ran.
  const status = session.statusLine.split(" · ").slice(1).join(" · ");
  return (
    <Page>
      <PageHeader
        title={session.title}
        subtitle={session.setupLine}
        actions={<StatusBadge tone={session.tone}>{status}</StatusBadge>}
      />
      <Panel title="Flows" trailing={session.flows.length || undefined}>
        {session.flows.length === 0 ? (
          <p className="px-lg py-md text-callout text-ink-subtle">No flow started.</p>
        ) : (
          session.flows.map((flow) => (
            <div
              key={flow.id}
              className="flex items-center gap-md border-b border-hairline px-lg py-sm last:border-b-0"
            >
              <StatusDot tone={flow.tone} />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-ink">{flow.name ?? flow.id}</span>
                <span className="truncate font-mono text-caption text-ink-subtle">{flow.id}</span>
              </span>
              <span className="text-callout text-ink-subtle tabular-nums">{flow.steps} steps</span>
              <span className="w-12 text-right font-mono text-callout text-ink-subtle tabular-nums">
                {flow.durationMs === undefined ? "–" : `${(flow.durationMs / 1000).toFixed(1)}s`}
              </span>
            </div>
          ))
        )}
      </Panel>
    </Page>
  );
}
