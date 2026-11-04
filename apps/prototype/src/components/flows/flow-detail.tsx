"use client";

import { Lock, Play, Server } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { CodeChip } from "@/components/ui/code-chip";
import { GradeBadge } from "@/components/ui/grade-badge";
import { Page, PageHeader } from "@/components/ui/page";
import { StatusBadge } from "@/components/ui/status";
import { TabPicker } from "@/components/ui/tab-picker";
import { TagChip } from "@/components/ui/tag-chip";
import type { FlowFile, Step } from "@/lib/projection";

const syntax = {
  key: "text-syntax-key",
  string: "text-syntax-string",
  value: "text-syntax-value",
  comment: "text-ink-subtle",
};

/** `FlowDetailView`: a flow in full, its steps or its YAML under the header. */
export function FlowDetail({ flow }: { flow: FlowFile }) {
  const [tab, setTab] = useState<"steps" | "yaml">("steps");
  return (
    <Page>
      <PageHeader
        title={flow.name}
        subtitle={
          <>
            <span className="font-mono">{flow.id}</span>
            {"  ·  "}
            {flow.intent}
          </>
        }
        actions={
          // Disabled as in the app: there's no Maestro exporter yet, and Run Flow isn't wired.
          <>
            <Button kind="secondary" disabled>
              Export to Maestro
            </Button>
            <Button kind="primary" disabled>
              <Play className="fill-current" /> Run Flow
            </Button>
          </>
        }
      />
      <div className="flex items-center gap-sm">
        <TabPicker
          selection={tab}
          onSelect={setTab}
          tabs={[
            { value: "steps", title: "Steps" },
            { value: "yaml", title: "YAML" },
          ]}
        />
        <span className="flex-1" />
        {flow.environments.map((environment) => (
          <span key={environment} className="flex items-center gap-xs text-caption text-ink-muted">
            <Server className="size-3" /> {environment}
          </span>
        ))}
        {flow.tags.map((tag) => (
          <TagChip key={tag} tag={tag} />
        ))}
      </div>
      {tab === "steps" ? (
        <section className="overflow-hidden rounded-panel border border-hairline bg-surface">
          {flow.steps.map((step) => (
            <StepRow key={step.id} step={step} />
          ))}
        </section>
      ) : (
        <div className="flex flex-col gap-sm">
          <pre className="overflow-x-auto rounded-panel border border-hairline bg-surface p-sm font-mono text-callout text-ink-muted">
            {flow.yaml.map((span, index) => (
              // The spans are the file in order and never reorder, so their index is their identity.
              // biome-ignore lint/suspicious/noArrayIndexKey: see above
              <span key={index} className={span.kind && syntax[span.kind]}>
                {span.text}
              </span>
            ))}
          </pre>
          <div className="flex justify-end gap-sm">
            <Button kind="ghost" disabled>
              Revert
            </Button>
            <Button kind="primary" disabled>
              Save
            </Button>
          </div>
        </div>
      )}
    </Page>
  );
}

function StepRow({ step }: { step: Step }) {
  return (
    <div className="flex items-start gap-md border-b border-hairline p-md last:border-b-0">
      <span className="w-[34px] shrink-0 font-mono text-callout text-ink-subtle">{step.id}</span>
      <div className="flex min-w-0 flex-col gap-xs">
        <span className="text-ink">{step.intent}</span>
        <span className="flex min-w-0 items-center gap-sm">
          <span className="font-mono text-callout text-glacier">{step.action}</span>
          {step.selector && <CodeChip text={step.selector} />}
          {step.detail && <CodeChip text={step.detail} isValue />}
        </span>
        {step.fallbacks.map((fallback) => (
          <span key={fallback} className="flex min-w-0 items-center gap-sm">
            <span className="font-mono text-callout text-ink-subtle">fallback</span>
            <CodeChip text={fallback} />
          </span>
        ))}
        {step.note && <span className="text-caption text-ink-subtle">{step.note}</span>}
      </div>
      <span className="ml-auto flex shrink-0 items-center gap-sm">
        {step.isOptional && <StatusBadge tone="neutral">optional</StatusBadge>}
        {step.isLocked && (
          <span title="Locked: a heal can't change this step">
            <StatusBadge tone="neutral" icon={<Lock className="size-2.5" />}>
              locked
            </StatusBadge>
          </span>
        )}
        {step.grade && <GradeBadge grade={step.grade} />}
      </span>
    </div>
  );
}
