import type { ApiNode, LayoutMode, Point2D, SimRole, TraceResult, VirtualDependency, WhatIfResult } from "../types";
import type { GraphIndex } from "./whatif";
import type { ThemePalette } from "./colors";

export interface GraphFilters {
  group: string | null;
  minimum: number;
  maximum: number | null;
  hubLimit: number;
}

export function matchesFilters(node: ApiNode, filters: GraphFilters) {
  return node.level >= filters.minimum && (filters.maximum === null || node.level <= filters.maximum)
    && (filters.group === null || (filters.group === "" ? !node.groups.length : node.groups.includes(filters.group)));
}

export interface BaseVisibilityInput {
  filters: GraphFilters;
  hidden: ReadonlySet<number>;
  local: Map<number, Point2D> | null;
  repo: string | null;
  cycles: boolean;
  optional: boolean;
}

export interface BaseVisibility {
  visible: Set<number>;
  hubs: Set<number>;
}

export function computeBaseVisibility(index: GraphIndex, input: BaseVisibilityInput): BaseVisibility {
  const { filters, hidden, local, repo, cycles, optional } = input;
  const visible = new Set<number>();
  const hubs = new Set<number>();
  for (const node of index.nodesById) {
    const id = node.id;
    if (hidden.has(id)) continue;
    if (local && !local.has(id)) continue;
    if (!local && (!matchesFilters(node, filters) || (repo !== null && node.repo !== repo) ||
      (cycles && (index.sccSizes.get(node.scc_id) ?? 0) < 2))) continue;
    visible.add(id);
    const degree = (index.hardRevDeps[id]?.length ?? 0) + (optional ? index.optRevDeps[id]?.length ?? 0 : 0);
    if (filters.hubLimit && degree > filters.hubLimit) hubs.add(id);
  }
  return { visible, hubs };
}

interface ViewInput extends BaseVisibilityInput {
  selected: number | null;
  hovered: number | null;
  explicitOnly: boolean;
  trace: TraceResult | null;
  simulation: WhatIfResult | null;
  base?: BaseVisibility;
}

export function graphView(index: GraphIndex, input: ViewInput) {
  const { local, cycles, optional, selected, hovered } = input;
  const base = input.base ?? computeBaseVisibility(index, input);
  const hubs = base.hubs;
  const visible = input.explicitOnly && !local ? new Set(base.visible) : base.visible;
  const nodeStride = Math.max(1, index.nodesById.length);

  const focus = selected ?? hovered;
  const anchor = focus !== null && visible.has(focus) ? focus : null;
  const direct = new Set<number>();
  const second = new Set<number>();
  const suppress = (source: number, target: number) => hubs.has(target) &&
    selected !== source && selected !== target && !local && !cycles;
  const collect = (id: number, result: Set<number>) => {
    const visit = (list: number[] | undefined, reverse: boolean) => {
      for (const other of list ?? []) {
        if (other === anchor || !visible.has(other) || direct.has(other)) continue;
        if (reverse ? suppress(other, id) : suppress(id, other)) continue;
        result.add(other);
      }
    };
    visit(index.hardDeps[id], false);
    visit(index.hardRevDeps[id], true);
    if (optional) {
      visit(index.optDeps[id], false);
      visit(index.optRevDeps[id], true);
    }
  };
  if (anchor !== null) {
    collect(anchor, direct);
    if (selected !== null) {
      for (const id of direct) collect(id, second);
    }
  }
  const roles = new Map<number, SimRole>();
  const plan = input.simulation;
  if (plan) {
    for (const id of plan.reclaimed_deps) roles.set(id, "reclaimed_dep");
    for (const id of plan.cascade_removed) roles.set(id, "cascade_removed");
    for (const item of plan.blocked_deps) roles.set(item.pkg, "blocked_dep");
    for (const id of plan.targets) roles.set(id, "target");
    for (const id of plan.blocked_targets) roles.set(id, "blocked_target");
  }
  const traceNodes = new Set<number>();
  const traceEdges = new Set<number>();
  for (const path of input.trace?.paths ?? []) {
    for (let position = 0; position < path.length; position += 1) {
      const id = path[position]!;
      traceNodes.add(id);
      if (position > 0) traceEdges.add(path[position - 1]! * nodeStride + id);
    }
  }
  if (input.explicitOnly && !local) {
    for (const id of visible) {
      if (index.nodesById[id]?.reason === "explicit" || roles.has(id) || traceNodes.has(id)) continue;
      if (selected !== null && (id === selected || direct.has(id))) continue;
      visible.delete(id);
      direct.delete(id);
      second.delete(id);
    }
  }
  const secondaryEdge = (source: number, target: number) =>
    (direct.has(source) && second.has(target)) || (direct.has(target) && second.has(source));
  return { visible, direct, second, anchor, suppress, secondaryEdge, roles, traceNodes, traceEdges, nodeStride };
}

export function overviewRadius(size: number, mode: LayoutMode, span: number) {
  if (mode === "radial") return size * Math.min(1, Math.max(0.5, span / 670));
  const scale = mode === "force" ? 0.76 : 0.61;
  return Math.max(span < 500 ? 1.15 : 1.6, size * Math.min(scale, span / 1100));
}

export function virtualGroups(dependencies: VirtualDependency[]) {
  const groups = new Map<string, { requirement: string; consumers: Set<number>; optional: Set<number>; providers: Set<number> }>();
  for (const { requirement, source, providers, kind } of dependencies) {
    const group = groups.get(requirement) ?? {
      requirement, consumers: new Set<number>(), optional: new Set<number>(), providers: new Set<number>(),
    };
    (kind === "depends" ? group.consumers : group.optional).add(source);
    for (const id of providers) group.providers.add(id);
    groups.set(requirement, group);
  }
  return [...groups.values()].sort((left, right) =>
    right.providers.size - left.providers.size || left.requirement.localeCompare(right.requirement));
}

export type VirtualGroup = ReturnType<typeof virtualGroups>[number];

export function indexVirtualGroupsByNode(groups: VirtualGroup[]): Map<number, VirtualGroup[]> {
  const byNode = new Map<number, VirtualGroup[]>();
  const attach = (id: number, group: VirtualGroup) => {
    const list = byNode.get(id);
    if (list) {
      if (list[list.length - 1] !== group) list.push(group);
    } else {
      byNode.set(id, [group]);
    }
  };
  for (const group of groups) {
    for (const id of group.consumers) attach(id, group);
    for (const id of group.optional) attach(id, group);
    for (const id of group.providers) attach(id, group);
  }
  return byNode;
}

export function drawGuides(context: CanvasRenderingContext2D, nodes: ApiNode[], mode: LayoutMode,
  visible: Set<number>, points: Point2D[], project: (point: Point2D) => Point2D,
  ungrouped: string, palette: ThemePalette) {
  if (mode === "radial" || mode === "force" || !visible.size) return;
  const layered = mode === "lr" || mode === "tb";
  const groups = new Map<string, { left: number; right: number; top: number; bottom: number; count: number }>();
  for (const id of visible) {
    const node = nodes[id]!;
    const label = layered ? String(node.level) : mode === "repo" ? node.repo : node.groups[0] ?? ungrouped;
    const { x, y } = points[id]!;
    const group = groups.get(label);
    if (!group) {
      groups.set(label, { left: x, right: x, top: y, bottom: y, count: 1 });
      continue;
    }
    group.left = Math.min(group.left, x);
    group.right = Math.max(group.right, x);
    group.bottom = Math.min(group.bottom, y);
    group.top = Math.max(group.top, y);
    group.count++;
  }
  const width = context.canvas.clientWidth;
  const height = context.canvas.clientHeight;
  context.save();
  context.textAlign = "center";
  context.textBaseline = "middle";
  context.font = layered ? "10px ui-monospace, monospace" :
    width < 500 ? "600 10px system-ui, sans-serif" : "600 12px system-ui, sans-serif";
  context.lineWidth = 4;
  context.lineJoin = "round";
  context.strokeStyle = palette.canvasBg;
  context.fillStyle = palette.labelColor;
  const boxes: { x: number; y: number; right: number }[] = [];
  const sorted = [...groups].sort(([first, left], [second, right]) =>
    layered ? Number(second) - Number(first) : right.count - left.count);
  for (const [label, bounds] of sorted) {
    const center = project({ x: (bounds.left + bounds.right) / 2, y: (bounds.top + bounds.bottom) / 2 });
    if (layered) {
      const horizontal = mode === "lr";
      const x = horizontal ? center.x : 18;
      const y = horizontal ? 17 : center.y;
      const major = Number(label) % 5 === 0 || sorted.length <= 10 || label === sorted[0]?.[0];
      context.globalAlpha = major ? 0.72 : 0.26;
      const length = major ? 8 : 4;
      context.fillRect(horizontal ? x : 31, horizontal ? 30 : y, horizontal ? 1 : length, horizontal ? length : 1);
      if (!major || boxes.some((box) => Math.hypot(box.x - x, box.y - y) < 23)) continue;
      context.strokeText(label, x, y);
      context.fillText(label, x, y);
      boxes.push({ x, y, right: x });
      continue;
    }
    const top = project({ x: bounds.left, y: bounds.top }).y;
    const title = width < 500 && bounds.count < 10 ? label : `${label} · ${bounds.count}`;
    const length = context.measureText(title).width;
    const x = Math.min(width - length - 6, Math.max(6, center.x - length / 2));
    const y = top - (width < 500 ? 14 : 20);
    if (center.x < 0 || center.x > width || y < 7 || y > height - 7) continue;
    const right = x + length;
    if (boxes.some((box) => Math.abs(box.y - y) < 17 && box.right + 8 > x && right + 8 > box.x)) continue;
    context.strokeText(title, x + length / 2, y);
    context.fillText(title, x + length / 2, y);
    boxes.push({ x, y, right });
  }
  context.restore();
}
