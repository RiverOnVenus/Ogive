import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { getNodeBaseColor } from "../graph/colors";
import { type GraphIndex, isolatedCycles } from "../graph/whatif";
import type { Messages } from "../i18n";
import type { ApiNode, ColorMode, GraphSummary, SizeMetricKey, ThemeMode, WhatIfResult } from "../types";
import { formatBytes } from "../utils/format";
import { Increment } from "./Increment";

export type ExplorerTab = "rankings" | "orphans" | "whatif";

interface ExplorerDrawerProps {
  t: Messages;
  theme: ThemeMode;
  colorMode: ColorMode;
  tab: ExplorerTab;
  onTabChange: (tab: ExplorerTab) => void;
  nodes: ApiNode[];
  summary: GraphSummary;
  index: GraphIndex;
  sizeMetric: SizeMetricKey;
  selectedId: number | null;
  explicitOnly: boolean;
  repoFilter: string | null;
  targets: number[];
  cascade: boolean;
  nosave: boolean;
  whatIfResult: WhatIfResult | null;
  verifyCommand: () => Promise<boolean>;
  onToggleNosave: () => void;
  onToggleCascade: () => void;
  onToggleTarget: (id: number) => void;
  onClearTargets: () => void;
  onNavigateNode: (id: number) => void;
  onClose: () => void;
}

export function ExplorerDrawer(props: ExplorerDrawerProps) {
  const { t, summary, tab, targets, whatIfResult } = props;
  const tabs = [
    ["rankings", t.tabRankings, null],
    ["orphans", t.tabOrphans, summary.orphan_packages],
    ["whatif", t.tabWhatIf, targets.length],
  ] as const;
  return (
    <aside class="drawer drawer-left" aria-label={t.explorer}>
      <div class="drawer-header">
        <div>
          <div class="eyebrow">{t.storage}</div>
          <div class="summary-value">{formatBytes(summary.total_installed_bytes)}</div>
          <div class="drawer-subtitle">{summary.total_packages.toLocaleString()} {t.pkgs}
            {" · "}{summary.explicit_packages.toLocaleString()} {t.explicit}</div>
        </div>
        <button class="icon-btn" title={t.close} onClick={props.onClose}>×</button>
      </div>
      <div class="drawer-tabs">
        {tabs.map(([key, label, count]) => (
          <button key={key} aria-pressed={tab === key} onClick={() => props.onTabChange(key)}>
            {label}{count !== null && <small>{count}</small>}
          </button>
        ))}
      </div>
      <div class="drawer-body" key={tab}>
        {tab === "whatif" ? <>
          <div class="between">
            <strong>{t.selectedTargets(targets.length)}</strong>
            {targets.length > 0 && <button class="link" onClick={props.onClearTargets}>{t.clear}</button>}
          </div>
          {!targets.length ? <p class="muted">{t.whatIfEmptyHint}</p> :
            <div class="chip-list">{targets.map((id) => (
              <button key={id} class="chip" onClick={() => props.onToggleTarget(id)}>
                {props.index.nodesById[id]?.name} ×
              </button>
            ))}</div>}
          <label class="toggle-label"><input type="checkbox" checked={props.cascade}
            onChange={props.onToggleCascade} />{t.cascadeToggle}</label>
          {whatIfResult && <Simulation key={whatIfResult.suggested_command} {...props} result={whatIfResult} />}
        </> : tab === "orphans" ? <Orphans {...props} /> : <Ranking {...props} />}
      </div>
    </aside>
  );
}

function Orphans(props: ExplorerDrawerProps) {
  const { t, nodes, index, repoFilter } = props;
  const orphans = useMemo(() => nodes.filter((node) => node.is_orphan), [nodes]);
  const optional = useMemo(() => nodes.filter((node) => node.reason === "dependency" &&
    (!repoFilter || node.repo === repoFilter) && index.hardRevDeps[node.id]?.length === 0 &&
    index.optRevDeps[node.id]?.length), [nodes, repoFilter, index]);
  const cycles = useMemo(() => isolatedCycles(index).filter((group) =>
    !repoFilter || group.some((node) => node.repo === repoFilter)), [index, repoFilter]);
  return <>
    <div class="muted">{t.orphanRule} <code>pacman -Qdt</code></div>
    <Ranking {...props} nodes={orphans} sizeMetric="exclusive_size" />
    {optional.length > 0 && <details class="related-packages">
      <summary>{t.optionalOnly} ({optional.length})</summary>
      <p class="muted">{t.optionalHint}</p>
      <Ranking {...props} nodes={optional} sizeMetric="isize" />
    </details>}
    {cycles.length > 0 && <details class="related-packages">
      <summary>{t.isolatedCycles} ({cycles.length})</summary>
      <p class="muted">{t.cycleHint}</p>
      {cycles.map((group) => <div class="chip-list" key={group[0]?.scc_id}>
        {group.map((node) => <button class="chip" key={node.id}
          onClick={() => props.onNavigateNode(node.id)}>{node.name}</button>)}
      </div>)}
    </details>}
  </>;
}

function Ranking(props: ExplorerDrawerProps) {
  const { t, tab, sizeMetric: metric, nodes, explicitOnly, repoFilter } = props;
  const [limit, setLimit] = useState(80);
  const labels = {
    exclusive_size: t.metricExclusive, isize: t.metricInstalled, csize: t.metricCsize,
    cssize: t.metricCssize, shared_apportioned_size: t.metricShared,
  };
  const ranked = useMemo(() => nodes.filter((node) =>
    (!repoFilter || node.repo === repoFilter) &&
    (tab === "orphans" || !explicitOnly || node.reason === "explicit"),
  ).sort((left, right) => right.metrics[metric] - left.metrics[metric] ||
    left.name.localeCompare(right.name)), [nodes, tab, metric, repoFilter, explicitOnly]);
  const maximum = Math.max(1, ranked[0]?.metrics[metric] ?? 0);
  const targetSet = useMemo(() => new Set(props.targets), [props.targets]);
  return (
    <div class="rank-list">
      {ranked.length > 0 && <div class="between eyebrow"><span>{labels[metric]}</span><span>{ranked.length} {t.pkgs}</span></div>}
      {!ranked.length && <p class="muted">{tab === "orphans" && !repoFilter ? t.noOrphansFound : t.noMatchingPackages}</p>}
      {ranked.slice(0, limit).map((node, position) => {
        const bytes = node.metrics[metric];
        const queued = targetSet.has(node.id);
        const action = queued ? t.removeFromWhatIf : t.simulateRemoval;
        return (
          <div key={node.id} class="rank-row" data-selected={node.id === props.selectedId}>
            <button class="rank-main" onClick={() => props.onNavigateNode(node.id)}>
              <small>{String(position + 1).padStart(2, "0")}</small>
              <span class="rank-name" title={node.name}>{node.name}</span>
              <span class="rank-size">{formatBytes(bytes)}</span>
              <span class="rank-track"><span style={{width: `${100 * bytes / maximum}%`,
                background: getNodeBaseColor(node, props.colorMode, props.theme)}} /></span>
            </button>
            <button class="rank-action" aria-pressed={queued} title={`${action} · ${node.name}`}
              onClick={() => props.onToggleTarget(node.id)}>{queued ? "−" : "+"}</button>
          </div>
        );
      })}
      {ranked.length > limit && <button class="btn" onClick={() => setLimit(limit + 80)}>
        {t.moreItems(ranked.length - limit)}
      </button>}
    </div>
  );
}

function Simulation(props: ExplorerDrawerProps & {result: WhatIfResult}) {
  const { t, result, index, onNavigateNode, targets } = props;
  const [candidate, setCandidate] = useState<number | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "done" | "error">("idle");
  const current = useRef<WhatIfResult | null>(result);
  useEffect(() => {
    current.current = result;
    return () => { current.current = null; };
  }, [result]);
  const copy = async () => {
    if (!await props.verifyCommand() || current.current !== result) return;
    try {
      await navigator.clipboard.writeText(result.suggested_command);
      setCopyState("done");
    } catch {
      setCopyState("error");
    }
  };
  const list = (ids: number[], label: string, warning = false) => ids.length > 0 && (
    <div class={warning ? "notice" : ""}>
      <div class="section-title">{label}</div>
      <div class="chip-list">{ids.map((id) => (
        <button key={id} class="chip" onClick={() => onNavigateNode(id)}>
          {index.nodesById[id]?.name}
          {ids === result.reclaimed_deps && ` · ${formatBytes(index.nodesById[id]!.metrics.isize)}`}
        </button>
      ))}</div>
    </div>
  );
  const explicit = result.cascade_removed.filter((id) => index.nodesById[id]?.reason === "explicit");
  const blocked = result.blocked_targets;
  return <>
    <div class="reclaim-banner" aria-live="polite">
      <div class="eyebrow">{t.totalReclaimable}</div>
      <div class="summary-value">{formatBytes(result.total_reclaim_bytes)}</div>
      <small>{t.whatIfSummaryCounts(targets.length - blocked.length,
        result.cascade_removed.length, result.reclaimed_deps.length)}</small>
    </div>
    {list(explicit, t.affected, true)}
    {list(blocked, t.blockedTargets(blocked.length), true)}
    {blocked.length > 0 && <small>{t.blockedTargetsHint}</small>}
    {result.suggested_command && <div>
      <div class="section-title">{t.suggestedCommand}</div>
      <label class="toggle-label"><input type="checkbox" checked={props.nosave}
        onChange={props.onToggleNosave} />{t.nosave}</label>
      <div class="command-box">
        <code>{result.suggested_command}</code>
        <button onClick={copy}>{copyState === "done" ? t.copied : t.copy}</button>
      </div>
      {copyState === "error" && <small role="alert">{t.copyError}</small>}
    </div>}
    {list(result.cascade_removed, t.cascadeRemoved(result.cascade_removed.length))}
    {list(result.reclaimed_deps, t.reclaimedDeps(result.reclaimed_deps.length))}
    {result.blocked_deps.length > 0 && <div>
      <div class="section-title">{t.blockedDeps(result.blocked_deps.length)}</div>
      {result.blocked_deps.map(({ pkg, blocked_by }) => (
        <div key={pkg} class="blocker-row">
          <div class="between">
            <button class="link" onClick={() => onNavigateNode(pkg)}>{index.nodesById[pkg]?.name}</button>
            <small>{formatBytes(index.nodesById[pkg]!.metrics.isize)}</small>
          </div>
          <small>{blocked_by.length ? t.keptBy : t.reasonExplicit}</small>
          <div class="chip-list">{blocked_by.map((id) => (
            <button key={id} class="chip" aria-pressed={candidate === id}
              onClick={() => setCandidate(id === candidate ? null : id)}>{index.nodesById[id]?.name}</button>
          ))}</div>
          {candidate !== null && blocked_by.includes(candidate) && !targets.includes(candidate) && <>
            <Increment t={t} candidate={candidate} index={index} preview={result} cascade={props.cascade} />
            <button class="link" onClick={() => props.onToggleTarget(candidate)}>
              + {t.add} {index.nodesById[candidate]?.name}
            </button>
          </>}
        </div>
      ))}
    </div>}
  </>;
}
