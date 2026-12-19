import { getRepoColor } from "../graph/colors";
import type { GraphIndex } from "../graph/whatif";
import type { Messages } from "../i18n";
import type { ApiNode, ThemeMode } from "../types";
import { formatBytes } from "../utils/format";

interface HoverTooltipProps {
  t: Messages;
  theme: ThemeMode;
  node: ApiNode;
  index: GraphIndex;
  x: number;
  y: number;
}

export function HoverTooltip(props: HoverTooltipProps) {
  const { t, node, index } = props;
  const depCount = index.hardDeps[node.id]?.length ?? 0;
  const revCount = index.hardRevDeps[node.id]?.length ?? 0;

  const left = Math.min(window.innerWidth - 290, Math.max(12, props.x + 16));
  const top = Math.min(window.innerHeight - 130, Math.max(54, props.y + 14));

  return (
    <div class="hover-tooltip" style={{ left: `${left}px`, top: `${top}px` }}>
      <div class="tooltip-title">
        <span
          class="legend-swatch"
          style={{ background: getRepoColor(node.repo, props.theme) }}
        />
        <span>{node.name}</span>
      </div>
      <div class="tooltip-meta">
        {node.repo} · {node.reason === "explicit" ? t.reasonExplicit : t.reasonDependency}
        {node.is_orphan ? ` · ${t.orphanTag}` : ""}
      </div>
      <div class="tooltip-meta">
        {t.metricExclusive}: {formatBytes(node.metrics.exclusive_size)} · {t.metricInstalled}:{" "}
        {formatBytes(node.metrics.isize)}
      </div>
      <div class="tooltip-meta">
        {t.tooltipDepends}: {depCount} · {t.tooltipRequiredBy}: {revCount}
      </div>
      <div class="tooltip-hint">{t.tooltipHint}</div>
    </div>
  );
}
