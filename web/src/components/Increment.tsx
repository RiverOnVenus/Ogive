import { useMemo } from "preact/hooks";
import { type GraphIndex, simulateWhatIf } from "../graph/whatif";
import type { Messages } from "../i18n";
import type { WhatIfResult } from "../types";
import { formatBytes } from "../utils/format";

export function Increment({ t, index, candidate, preview, cascade }: {
  t: Messages;
  index: GraphIndex;
  candidate: number;
  preview: WhatIfResult;
  cascade: boolean;
}) {
  const next = useMemo(() => simulateWhatIf(index, [...preview.targets, candidate], cascade, false),
    [index, preview, candidate, cascade]);
  const change = next.total_reclaim_bytes - preview.total_reclaim_bytes;
  const previous = new Set(preview.reclaimed_deps);
  const added = next.reclaimed_deps.filter((id) => !previous.has(id));
  return (
    <div class="increment">
      <div class="between">{t.incremental}
        <strong>{change < 0 ? "−" : "+"}{formatBytes(Math.abs(change))}</strong>
      </div>
      {added.length > 0 && <small>{t.newDeps} · {added.slice(0, 4).map((id) =>
        index.nodesById[id]?.name).join(", ")} {added.length > 4 && t.moreItems(added.length - 4)}</small>}
    </div>
  );
}
