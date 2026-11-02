"use client";

import { usePathname } from "next/navigation";

import { InspectorRow, InspectorSection } from "@/components/ui/page";
import { normalized, sessionAt } from "@/components/window/routes";
import type { Projection, Session } from "@/lib/projection";

/** The inspector follows the page: a session's facts, the runs' totals, then the checkout. */
export function Inspector({ projection: { project, sessions } }: { projection: Projection }) {
  const path = normalized(usePathname());
  const session = sessionAt(path, sessions);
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
