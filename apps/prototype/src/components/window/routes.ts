import {
  Bandage,
  CirclePlay,
  LayoutGrid,
  type LucideIcon,
  SlidersHorizontal,
  Workflow,
} from "lucide-react";

import type { FlowFile, Projection, Session } from "@/lib/projection";

/** The sidebar's places, as the app's `Route` lists them; Overview is the project's home. */
export const places: {
  href: string;
  title: string;
  icon: LucideIcon;
  count?: "flows" | "environments";
}[] = [
  { href: "/", title: "Overview", icon: LayoutGrid },
  { href: "/flows", title: "Flows", icon: Workflow, count: "flows" },
  { href: "/runs", title: "Runs", icon: CirclePlay },
  { href: "/heal", title: "Heal Inbox", icon: Bandage },
  { href: "/environments", title: "Environments", icon: SlidersHorizontal, count: "environments" },
];

export const sessionHref = (session: Session) => `/runs/${session.id}`;

/** The pathname without the trailing slash the export's folders give it. */
export const normalized = (pathname: string) => pathname.replace(/(.)\/$/, "$1");

/** Whether a place's row is selected: Flows stays selected on a flow's page, as in the app. */
export function isAt(place: string, pathname: string): boolean {
  const path = normalized(pathname);
  return path === place || (place === "/flows" && path.startsWith("/flows/"));
}

/** The flow a pathname shows, if it's a flow's page. */
export function flowAt(pathname: string, flows: FlowFile[]): FlowFile | undefined {
  return flows.find((flow) => `/flows/${flow.id}` === normalized(pathname));
}

/** The session a pathname shows, if it's a session's page. */
export function sessionAt(pathname: string, sessions: Session[]): Session | undefined {
  return sessions.find((session) => sessionHref(session) === normalized(pathname));
}

/** The toolbar's crumbs: a session is one of the runs, Claude Code one of the agents. */
export function crumbs(
  pathname: string,
  { project, flows, sessions }: Projection,
): { href: string; title: string }[] {
  const path = normalized(pathname);
  const home = { href: "/", title: project.name };
  const session = sessionAt(path, sessions);
  if (session)
    return [home, { href: "/runs", title: "Runs" }, { href: path, title: session.title }];
  const flow = flowAt(path, flows);
  if (flow) return [home, { href: "/flows", title: "Flows" }, { href: path, title: flow.name }];
  if (path.startsWith("/agents")) {
    const agents = { href: "/agents", title: "Agents" };
    return path === "/agents/claude-code"
      ? [home, agents, { href: path, title: "Claude Code" }]
      : [home, agents];
  }
  const place = places.find((place) => place.href === path);
  return place && place.href !== "/" ? [home, place] : [home, { href: "/", title: "Overview" }];
}
