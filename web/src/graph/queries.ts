import { useEffect, useMemo, useState } from "preact/hooks";
import type { GraphApiPayload, TraceResult, WhatIfResult } from "../types";
import { type GraphIndex, simulateWhatIf, traceExplicitPaths } from "./whatif";

export class StaleSnapshot extends Error {}

async function query<Result>(path: string, options: RequestInit): Promise<Result> {
  const response = await fetch(path, options);
  if (response.status === 409) throw new StaleSnapshot();
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.json();
}

export function useSnapshotQuery<Result>(
  request: (() => Promise<Result>) | null,
  onError: (error: unknown) => void,
) {
  const [reply, setReply] = useState<{request: typeof request; result: Result} | null>(null);
  useEffect(() => {
    if (!request) return;
    let active = true;
    void request().then(
      (result) => { if (active) setReply({ request, result }); },
      (error) => { if (active) onError(error); },
    );
    return () => { active = false; };
  }, [request, onError]);
  return reply?.request === request ? reply.result : null;
}

export function useTraceRequest(
  payload: GraphApiPayload | null, index: GraphIndex | null, offline: boolean,
  id: number | null, optional: boolean,
) {
  return useMemo(() => {
    if (!index || !payload || id === null) return null;
    const node = index.nodesById[id];
    if (!node) return null;
    const params = new URLSearchParams({ snapshot_id: payload.snapshot_id, include_opt: String(optional) });
    return () => offline
      ? Promise.resolve(traceExplicitPaths(index, id, optional))
      : query<TraceResult>(`/api/trace/${encodeURIComponent(node.name)}?${params}`, {});
  }, [payload, index, offline, id, optional]);
}

export function useSimulationRequest(
  payload: GraphApiPayload | null, index: GraphIndex | null, offline: boolean,
  targets: number[], cascade: boolean, nosave: boolean,
) {
  return useMemo(() => {
    if (!index || !payload || !targets.length) return null;
    return () => offline
      ? Promise.resolve(simulateWhatIf(index, targets, cascade, nosave))
      : query<WhatIfResult>("/api/whatif", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ snapshot_id: payload.snapshot_id, targets, cascade, nosave }),
        });
  }, [payload, index, offline, targets, cascade, nosave]);
}
