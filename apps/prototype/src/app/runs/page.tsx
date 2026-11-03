import { Play } from "lucide-react";
import Link from "next/link";

import { Button } from "@/components/ui/button";
import { Page, PageHeader } from "@/components/ui/page";
import { StatusBadge } from "@/components/ui/status";
import { sessionHref } from "@/components/window/routes";
import { loadProjection } from "@/lib/projection";

/** The app's `RunsColumns`: every column but Selection has a fixed width. */
const columns = "grid grid-cols-[96px_1fr_120px_56px_72px] items-center gap-md px-md py-sm";

/** The project's runs, newest first, as the app's `RunsView`: a row per session, a click opens it. */
export default function Runs() {
  const { sessions } = loadProjection();
  return (
    <Page>
      <PageHeader
        title="Runs"
        subtitle="Every run of this project, newest first"
        actions={
          <Button kind="primary">
            <Play className="fill-current" /> New Run
          </Button>
        }
      />
      {sessions.length === 0 ? (
        <p className="text-callout text-ink-subtle">
          No runs yet. Run the project&apos;s flows, here or with <code>crampet run</code>.
        </p>
      ) : (
        <section className="overflow-hidden rounded-panel border border-hairline bg-surface">
          <div className={`${columns} text-caption font-medium text-ink-subtle`}>
            <span>Started</span>
            <span>Selection</span>
            <span>Result</span>
            <span className="text-right">Flows</span>
            <span className="text-right">Duration</span>
          </div>
          {sessions.map((session) => (
            <Link
              key={session.id}
              href={sessionHref(session)}
              className={`${columns} border-t border-hairline hover:bg-raised`}
            >
              <span className="truncate text-ink-subtle">{session.age}</span>
              <span className="truncate font-medium text-ink">{session.title}</span>
              <span>
                <StatusBadge tone={session.tone}>{session.resultTitle}</StatusBadge>
              </span>
              <span className="text-right tabular-nums">{session.flowsText}</span>
              <span className="text-right font-mono text-callout text-ink-subtle tabular-nums">
                {session.duration ?? "–"}
              </span>
            </Link>
          ))}
        </section>
      )}
    </Page>
  );
}
