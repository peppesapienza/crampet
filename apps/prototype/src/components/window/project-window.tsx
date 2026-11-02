"use client";

import { useEffect, useState } from "react";

import { Inspector } from "@/components/window/inspector";
import { Sidebar } from "@/components/window/sidebar";
import { Toolbar } from "@/components/window/toolbar";
import type { Projection } from "@/lib/projection";

/** The project window: sidebar, toolbar and inspector stay as the routes change the page. */
export function ProjectWindow({
  projection,
  children,
}: {
  projection: Projection;
  children: React.ReactNode;
}) {
  const [isLight, setLight] = useState(false);
  const [showsInspector, setShowsInspector] = useState(true);

  useEffect(() => {
    document.documentElement.className = isLight ? "light" : "dark";
  }, [isLight]);

  // ⌥⌘I toggles the inspector, as in the app.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.altKey && event.metaKey && event.code === "KeyI") setShowsInspector((s) => !s);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="grid h-dvh min-w-[1120px] grid-cols-[248px_1fr] overflow-hidden bg-canvas text-body text-ink">
      <Sidebar projection={projection} />
      <div className="grid min-h-0 min-w-0 grid-rows-[52px_1fr]">
        <Toolbar
          projection={projection}
          isLight={isLight}
          toggleTheme={() => setLight(!isLight)}
          toggleInspector={() => setShowsInspector(!showsInspector)}
        />
        <div className="grid min-h-0 min-w-0 grid-cols-[1fr_auto]">
          <main className="min-w-0 overflow-y-auto">{children}</main>
          {showsInspector && (
            <aside className="flex w-[300px] flex-col gap-lg overflow-y-auto border-l border-hairline bg-sidebar p-lg">
              <Inspector projection={projection} />
            </aside>
          )}
        </div>
      </div>
    </div>
  );
}
