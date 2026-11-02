import type { NextConfig } from "next";

// A static export with a folder per route (ADR-0018). Served under a path of its own, it's built
// with that path in PROTOTYPE_BASE_PATH so links and assets resolve under it.
const config: NextConfig = {
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  basePath: process.env.PROTOTYPE_BASE_PATH ?? "",
};

export default config;
