import type { Metadata } from "next";
import "./globals.css";

import { ProjectWindow } from "@/components/window/project-window";
import { loadProjection } from "@/lib/projection";

export const metadata: Metadata = {
  title: "Crampet for Mac",
  description: "The Mac app's design prototype, rendering the app's recorded sessions.",
};

/** Every route is a page of the one project window, as in the app. */
export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className="dark">
      <body className="font-sans text-body">
        <ProjectWindow projection={loadProjection()}>{children}</ProjectWindow>
      </body>
    </html>
  );
}
