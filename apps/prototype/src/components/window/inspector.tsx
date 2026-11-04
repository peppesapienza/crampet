"use client";

import { usePathname } from "next/navigation";

import { GradeBadge } from "@/components/ui/grade-badge";
import { InspectorRow, InspectorSection } from "@/components/ui/page";
import { StatusBadge } from "@/components/ui/status";
import { flowAt, normalized, sessionAt } from "@/components/window/routes";
import type { Projection, Session } from "@/lib/projection";

/** The inspector follows the page: a session's facts, the runs' totals, then the checkout. */
export function Inspector({
  projection: { project, flows, grades, sessions },
}: {
  projection: Projection;
}) {
  const path = normalized(usePathname());
  const session = sessionAt(path, sessions);
  const flow = flowAt(path, flows);
  const count = (tone: Session["tone"]) => sessions.filter((s) => s.tone === tone).length;
  return (
    <>
      {session && (
        <InspectorSection title="Session">
          <InspectorRow label="Phase">{session.phase}</InspectorRow>
          <InspectorRow label="Started">
            {new Date(session.startedAt).toUTCString().slice(5, 22)}
          </InspectorRow>
          {session.durationSeconds !== undefined && (
            <InspectorRow label="Duration">{session.durationSeconds}s</InspectorRow>
          )}
          <InspectorRow label="Flows">{session.flows.length}</InspectorRow>
        </InspectorSection>
      )}
      {path === "/flows" && (
        // `FlowGradesSection`: how many flows have each grade as their weakest.
        <InspectorSection title="Weakest Selector">
          {grades.map(({ grade, basis }) => (
            <InspectorRow
              key={grade}
              label={
                <span className="flex items-center gap-sm">
                  <GradeBadge grade={grade} /> {basis}
                </span>
              }
            >
              {flows.filter((flow) => flow.grade === grade).length}
            </InspectorRow>
          ))}
        </InspectorSection>
      )}
      {flow && (
        // `FlowInspectorSections`: how it last ran and what it needs to run.
        <>
          <InspectorSection title="Last Run">
            {flow.lastResult ? (
              <>
                <InspectorRow label="Result">
                  <StatusBadge tone={flow.lastResult.tone}>{flow.lastResult.title}</StatusBadge>
                </InspectorRow>
                <InspectorRow label="Finished">{flow.lastResult.finished}</InspectorRow>
                <InspectorRow label="Duration">{flow.lastResult.duration}</InspectorRow>
                {flow.lastResult.stoppedAt && (
                  <InspectorRow label="Stopped At">
                    <span className="font-mono">{flow.lastResult.stoppedAt}</span>
                  </InspectorRow>
                )}
              </>
            ) : (
              <p className="text-callout text-ink-subtle">Never run</p>
            )}
          </InspectorSection>
          <InspectorSection title="Needs">
            <InspectorRow label="Variables">{names(flow.valueNames)}</InspectorRow>
            <InspectorRow label="Secrets">{names(flow.secretNames)}</InspectorRow>
            <InspectorRow label="Environments">
              {flow.environments.length === 0 ? "any" : flow.environments.join(", ")}
            </InspectorRow>
          </InspectorSection>
        </>
      )}
      {path === "/runs" && (
        <InspectorSection title="Runs">
          <InspectorRow label="Total">{sessions.length}</InspectorRow>
          <InspectorRow label="Running">{count("running")}</InspectorRow>
          <InspectorRow label="Passed">{count("pass")}</InspectorRow>
          <InspectorRow label="Failed">{count("fail")}</InspectorRow>
        </InspectorSection>
      )}
      {!path.startsWith("/agents") && (
        <InspectorSection title="Checkout">
          <InspectorRow label="Folder">
            <span className="font-mono text-caption">{project.folder}</span>
          </InspectorRow>
          <InspectorRow label="Project ID">
            <span className="font-mono text-caption">{project.id}</span>
          </InspectorRow>
        </InspectorSection>
      )}
    </>
  );
}

function names(names: string[]) {
  return names.length === 0 ? (
    "none"
  ) : (
    <span className="flex flex-col font-mono">
      {names.map((name) => (
        <span key={name}>{name}</span>
      ))}
    </span>
  );
}
