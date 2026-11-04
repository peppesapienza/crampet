import { FlowTable } from "@/components/flows/flow-table";
import { loadProjection } from "@/lib/projection";

export default function Flows() {
  return <FlowTable flows={loadProjection().flows} />;
}
