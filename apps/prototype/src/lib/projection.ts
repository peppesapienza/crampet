import { readFileSync } from "node:fs";
import path from "node:path";

/** A status's meaning, as the app's `StatusTone` names it. */
export type Tone = "neutral" | "running" | "pass" | "fail" | "attention" | "agent";

/**
 * The recorded sessions as the app's reducers project them: written by packages/ui's
 * `PrototypeExportTests`, never by hand (ADR-0018).
 */
export type Projection = {
  project: {
    id: string;
    name: string;
    folder: string;
    device: string;
    os: string;
    flows: number;
    environments: number;
  };
  flows: FlowFile[];
  grades: { grade: Grade; basis: string }[];
  now: string;
  sessions: Session[];
};

/** A selector's grade, A (best) to F, as `ElementSelector.Grade` letters it. */
export type Grade = "A" | "B" | "C" | "D" | "F";

/** A flow file as the Flows table and a flow's page show it, steps worded as `StepRow`. */
export type FlowFile = {
  id: string;
  name: string;
  intent: string;
  tags: string[];
  environments: string[];
  valueNames: string[];
  secretNames: string[];
  grade?: Grade;
  steps: Step[];
  lastResult?: {
    title: string;
    tone: Tone;
    finished: string;
    duration: string;
    stoppedAt?: string;
  };
  /** The canonical YAML in runs, each coloured as the app's editor colours it. */
  yaml: { text: string; kind?: "key" | "string" | "value" | "comment" }[];
};

export type Step = {
  id: string;
  intent: string;
  action: string;
  detail?: string;
  selector?: string;
  fallbacks: string[];
  grade?: Grade;
  isLocked: boolean;
  isOptional: boolean;
  note?: string;
};

export type Session = {
  id: string;
  title: string;
  age: string;
  statusLine: string;
  tone: Tone;
  startedAt: string;
  setupLine: string;
  phase: string;
  durationSeconds?: number;
  /** The Runs table's Result, Flows and Duration columns, as the app words them. */
  resultTitle: string;
  flowsText: string;
  duration?: string;
  flows: {
    id: string;
    name?: string;
    status?: string;
    tone: Tone;
    durationMs?: number;
    steps: number;
  }[];
};

/** Read at build time: the export holds no data of its own. */
export function loadProjection(): Projection {
  const file = path.join(process.cwd(), "../../packages/ui/Fixtures/sessions/projected.json");
  return JSON.parse(readFileSync(file, "utf8")) as Projection;
}
