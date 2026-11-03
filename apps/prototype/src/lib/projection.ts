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
  now: string;
  sessions: Session[];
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
