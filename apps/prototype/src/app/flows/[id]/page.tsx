import { notFound } from "next/navigation";

import { FlowDetail } from "@/components/flows/flow-detail";
import { loadProjection } from "@/lib/projection";

// The export has a page per flow of the fixture app and no others.
export const dynamicParams = false;

export function generateStaticParams() {
  return loadProjection().flows.map((flow) => ({ id: flow.id }));
}

export default async function FlowPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const flow = loadProjection().flows.find((flow) => flow.id === id);
  if (!flow) notFound();
  return <FlowDetail flow={flow} />;
}
