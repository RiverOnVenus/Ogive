import type { GraphIndex } from "../graph/whatif";
import type { VirtualGroup } from "../graph/view";
import type { Messages } from "../i18n";
import type { ApiNode, TraceResult, WhatIfResult } from "../types";
import { formatBytes, formatDate } from "../utils/format";
import { Increment } from "./Increment";

interface PackageDrawerProps {
  t: Messages;
  node: ApiNode;
  index: GraphIndex;
  trace: TraceResult | null;
  traceIncludeOpt: boolean;
  onToggleTraceOpt: () => void;
  inWhatIf: boolean;
  onToggleWhatIfTarget: (id: number) => void;
  onNavigateNode: (id: number) => void;
  onClose: () => void;
  depth: 0 | 1 | 2;
  onDepth: (depth: 0 | 1 | 2) => void;
  targets: number[];
  cascade: boolean;
  preview: WhatIfResult | null;
  onHide: () => void;
  virtualGroups: VirtualGroup[];
  onVirtual: (requirement: string) => void;
}

export function PackageDrawer(props: PackageDrawerProps) {
  const { t, node, index } = props;
  const hardDeps = index.hardDeps[node.id] ?? [];
  const hardRevDeps = index.hardRevDeps[node.id] ?? [];
  const optDeps = index.optDeps[node.id] ?? [];
  const optRevDeps = index.optRevDeps[node.id] ?? [];
  const optionalFor = optRevDeps.length > 0 && (
    <PackageListSection title={t.optionalFor(optRevDeps.length)} noneLabel={t.none}
      moreLabel={t.moreItems} ids={optRevDeps} index={index} onNavigate={props.onNavigateNode} />
  );
  const sccSize = index.sccSizes.get(node.scc_id) ?? 1;
  const virtual = props.virtualGroups;

  return (
    <aside class="drawer drawer-right">
      <div class="drawer-header">
        <div>
          <h2 class="drawer-title">{node.name}</h2>
          <div class="drawer-subtitle">
            {node.version} · {node.repo} ·{" "}
            {node.reason === "explicit" ? t.reasonExplicit : t.reasonDependency}
            {node.is_orphan ? ` · ${t.orphanTag}` : ""}
            {sccSize > 1 ? ` · ${t.cycleTag(sccSize)}` : ""}
          </div>
        </div>
        <button type="button" class="btn" onClick={props.onClose}>
          {t.close}
        </button>
      </div>

      <div class="drawer-body">
        {node.desc && <div>{node.desc}</div>}
        {!hardRevDeps.length && optionalFor}

        <div class="chip-list">
          <span class="pill">
            {t.level} {node.level}
          </span>
          <span class="pill">
            {t.installedDate} {formatDate(node.install_date)}
          </span>
          {node.groups.map((grp) => (
            <span key={grp} class="pill">
              {t.groupPrefix}: {grp}
            </span>
          ))}
        </div>

        <div>
          {props.targets.length > 0 && !props.inWhatIf && props.preview && (
            <Increment t={t} index={index} candidate={node.id} preview={props.preview} cascade={props.cascade} />
          )}
          <div class="package-actions">
          <button
            type="button"
            class={`btn ${props.inWhatIf ? "btn-active" : "primary"}`}
            onClick={() => props.onToggleWhatIfTarget(node.id)}
          >
            {props.inWhatIf ? t.removeFromWhatIf : t.simulateRemoval}
          </button>
          <button class="btn" onClick={() => props.onDepth(props.depth ? 0 : 1)}>
            {props.depth ? t.fullGraph : t.oneHop}
          </button>
          <button class="btn hide-node" onClick={props.onHide}>{t.hideNode}</button>
          </div>
        </div>

        <div>
          <div class="section-title">{t.diskMetrics}</div>
          <div class="metrics-grid">
            <div class="metric-card">
              <div class="metric-name">{t.metricInstalled}</div>
              <div class="metric-val">{formatBytes(node.metrics.isize)}</div>
            </div>
            <div class="metric-card">
              <div class="metric-name">{t.metricExclusive}</div>
              <div class="metric-val">{formatBytes(node.metrics.exclusive_size)}</div>
            </div>
            <div class="metric-card">
              <div class="metric-name">{t.metricCsize}</div>
              <div class="metric-val">{formatBytes(node.metrics.csize)}</div>
            </div>
            <div class="metric-card">
              <div class="metric-name">{t.metricCssize}</div>
              <div class="metric-val">{formatBytes(node.metrics.cssize)}</div>
            </div>
            <div class="metric-card" style={{ gridColumn: "span 2" }}>
              <div class="metric-name">{t.metricShared}</div>
              <div class="metric-val">{formatBytes(node.metrics.shared_apportioned_size)}</div>
            </div>
          </div>
        </div>

        <div>
          <div class="section-title">
            <span>{t.whyInstalled}</span>
            <label class="toggle-label">
              <input
                type="checkbox"
                checked={props.traceIncludeOpt}
                onChange={props.onToggleTraceOpt}
              />
              <span>{t.optToggle}</span>
            </label>
          </div>
          {props.trace === null ? (
            <div class="muted">{t.computingTrace}</div>
          ) : props.trace.paths.length === 0 ? (
            <div class="muted">
              {props.trace.is_explicit ? t.explicitNoHolders : t.noExplicitPath}
            </div>
          ) : (
            <div>
              {props.trace.paths.slice(0, 10).map((path, pIdx) => (
                <div key={pIdx} class="trace-path">
                  {path.map((stepId, sIdx) => {
                    const stepNode = index.nodesById[stepId];
                    return (
                      <span
                        key={`${pIdx}-${stepId}`}
                        style={{ display: "inline-flex", gap: "4px", alignItems: "center" }}
                      >
                        {sIdx > 0 && <span class="trace-arrow">→</span>}
                        <button
                          type="button"
                          class="chip"
                          onClick={() => props.onNavigateNode(stepId)}
                        >
                          {stepNode?.name ?? String(stepId)}
                        </button>
                      </span>
                    );
                  })}
                </div>
              ))}
              {props.trace.paths.length > 10 && (
                <div class="muted">{t.morePaths(props.trace.paths.length - 10)}</div>
              )}
            </div>
          )}
        </div>

        {virtual.length > 0 && <div>
          <div class="section-title">{t.virtual} ({virtual.length})</div>
          <div class="chip-list">{virtual.map((group) =>
            <button class="chip" key={group.requirement} onClick={() => props.onVirtual(group.requirement)}>
              {group.requirement} ↗
            </button>)}</div>
        </div>}
        <PackageListSection
          title={t.dependsOn(hardDeps.length)}
          noneLabel={t.none}
          moreLabel={t.moreItems}
          ids={hardDeps}
          index={index}
          onNavigate={props.onNavigateNode}
        />

        <PackageListSection
          title={t.requiredBy(hardRevDeps.length)}
          noneLabel={t.none}
          moreLabel={t.moreItems}
          ids={hardRevDeps}
          index={index}
          onNavigate={props.onNavigateNode}
        />

        {hardRevDeps.length > 0 && optionalFor}
        {optDeps.length > 0 && (
          <PackageListSection
            title={t.optionalDeps(optDeps.length)}
            noneLabel={t.none}
            moreLabel={t.moreItems}
            ids={optDeps}
            index={index}
            onNavigate={props.onNavigateNode}
          />
        )}

        {node.provides.length > 0 && (
          <div>
            <div class="section-title">{t.provides(node.provides.length)}</div>
            <div class="chip-list">
              {node.provides.slice(0, 24).map((prov) => (
                <span key={prov} class="pill">
                  {prov}
                </span>
              ))}
              {node.provides.length > 24 && (
                <span class="pill">{t.moreItems(node.provides.length - 24)}</span>
              )}
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}

function PackageListSection(props: {
  title: string;
  noneLabel: string;
  moreLabel: (n: number) => string;
  ids: number[];
  index: GraphIndex;
  onNavigate: (id: number) => void;
}) {
  return (
    <div>
      <div class="section-title">{props.title}</div>
      {props.ids.length === 0 ? (
        <div class="muted">{props.noneLabel}</div>
      ) : (
        <div class="chip-list">
          {props.ids.slice(0, 40).map((id) => (
            <button
              key={id}
              type="button"
              class="chip"
              onClick={() => props.onNavigate(id)}
            >
              {props.index.nodesById[id]?.name ?? String(id)}
            </button>
          ))}
          {props.ids.length > 40 && (
            <span class="pill">{props.moreLabel(props.ids.length - 40)}</span>
          )}
        </div>
      )}
    </div>
  );
}
