import type { GraphApiPayload, GraphEdge, LayoutMode, Point2D } from "../types";
import { computeAllLayoutViews, type ComputedLayouts } from "./layouts";
import type { VisualState } from "./sigmaController";
import type { ThemePalette } from "./colors";

export function drift(point: Point2D, base: Point2D, mode: LayoutMode, time: number, strength: number, blend: number) {
  const { x, y } = base;
  if (mode === "radial") {
    const radius = Math.hypot(x, y);
    const angle = strength * 0.038 * Math.sin(time * 0.55 + radius * 0.009);
    const cosine = Math.cos(angle);
    const sine = Math.sin(angle);
    const nextX = point.x + (x * cosine - y * sine - point.x) * blend;
    const nextY = point.y + (x * sine + y * cosine - point.y) * blend;
    const scale = radius / (Math.hypot(nextX, nextY) || 1);
    point.x = nextX * scale;
    point.y = nextY * scale;
    return;
  }
  const amplitude = strength * (mode === "force" ? 18 : 9);
  point.x = mode === "lr" ? x : point.x + (x + amplitude * Math.sin(time * 0.67 + y / 200) - point.x) * blend;
  point.y = mode === "tb" ? y : point.y + (y + amplitude * Math.sin(time * 0.54 + x / 200) - point.y) * blend;
}

interface IndexedEdge {
  index: number;
  edge: GraphEdge;
}

export function flowMarkers(edges: GraphEdge[], time: number) {
  const slots = Math.min(24, edges.length);
  return Array.from({ length: slots }, (_, slot) => {
    const start = Math.floor(slot * edges.length / slots);
    const end = Math.floor((slot + 1) * edges.length / slots);
    const cycle = time / 2.8 + slot * 0.618;
    return { edge: edges[start + Math.floor(cycle) % (end - start)]!, progress: cycle % 1 };
  });
}

export class NodeMotion {
  readonly points: Point2D[];
  readonly layouts: ComputedLayouts;
  edges: GraphEdge[] | null = null;
  private directEdges: GraphEdge[] = [];
  private readonly incidentByNode: IndexedEdge[][];
  private readonly edgeByPair: Map<number, IndexedEdge>;
  private readonly nodeStride: number;
  private frame: number | null = null;
  private elapsed = 0;
  private last = 0;
  private transition: { from: Point2D[]; start: number } | null = null;

  constructor(private readonly payload: GraphApiPayload, private state: VisualState,
    private readonly render: (phase: "idle" | "moving" | "settled") => void) {
    this.layouts = computeAllLayoutViews(payload);
    if (state.portrait) this.orientClusters(true);
    this.points = payload.nodes.map(({ id }) => ({ ...this.target(id) }));

    const n = payload.nodes.length;
    this.nodeStride = Math.max(1, n);
    this.incidentByNode = Array.from({ length: n }, () => []);
    this.edgeByPair = new Map<number, IndexedEdge>();
    for (let i = 0; i < payload.edges.length; i += 1) {
      const edge = payload.edges[i]!;
      const item: IndexedEdge = { index: i, edge };
      this.incidentByNode[edge.source]?.push(item);
      if (edge.target !== edge.source) {
        this.incidentByNode[edge.target]?.push(item);
      }
      this.edgeByPair.set(edge.source * this.nodeStride + edge.target, item);
    }
  }

  get moving() {
    return this.transition !== null;
  }

  private target(id: number) {
    return this.state.neighborhood?.get(id) ?? this.layouts[this.state.layoutMode][id]!;
  }

  private orientClusters(portrait: boolean) {
    for (const mode of ["repo", "group"] as const) {
      this.layouts[mode] = this.payload.nodes.map(({ layout }) => {
        const { x, y } = layout[mode];
        return portrait ? { x: -y, y: -x } : layout[mode];
      });
    }
  }

  private collectFocusedEdges(state: VisualState): GraphEdge[] | null {
    const { anchor, visible, suppress, secondaryEdge, traceEdges, direct, nodeStride } = state.view;
    if (anchor === null || state.searchMatchIds.size || state.whatIfActive) return null;
    if (state.edgesMode === "off") return [];

    const seen = new Set<number>();
    const secondary: IndexedEdge[] = [];
    const directList: IndexedEdge[] = [];
    const traced: IndexedEdge[] = [];

    const visit = (item: IndexedEdge) => {
      if (seen.has(item.index)) return;
      seen.add(item.index);
      const { edge } = item;
      const { source, target } = edge;
      if (!visible.has(source) || !visible.has(target)) return;
      if (edge.kind === "optdepends" && !state.showOptEdges) return;
      if (state.cyclesOnly && !state.neighborhood && !edge.is_cycle) return;
      if (traceEdges.size > 0 && traceEdges.has(source * nodeStride + target)) {
        traced.push(item);
        return;
      }
      if (suppress(source, target)) return;
      if (source === anchor || target === anchor) directList.push(item);
      else if (secondaryEdge(source, target)) secondary.push(item);
    };

    const anchorEdges = this.incidentByNode[anchor];
    if (anchorEdges) {
      for (let i = 0; i < anchorEdges.length; i += 1) visit(anchorEdges[i]!);
    }
    if (state.view.second.size > 0) {
      for (const id of direct) {
        const list = this.incidentByNode[id];
        if (!list) continue;
        for (let i = 0; i < list.length; i += 1) visit(list[i]!);
      }
    }
    if (traceEdges.size > 0) {
      for (const pairKey of traceEdges) {
        const item = this.edgeByPair.get(pairKey);
        if (item) visit(item);
      }
    }

    const byIndex = (a: IndexedEdge, b: IndexedEdge) => a.index - b.index;
    secondary.sort(byIndex);
    directList.sort(byIndex);
    traced.sort(byIndex);
    const out: GraphEdge[] = new Array<GraphEdge>(secondary.length + directList.length + traced.length);
    let pos = 0;
    for (let i = 0; i < secondary.length; i += 1) out[pos++] = secondary[i]!.edge;
    for (let i = 0; i < directList.length; i += 1) out[pos++] = directList[i]!.edge;
    for (let i = 0; i < traced.length; i += 1) out[pos++] = traced[i]!.edge;
    return out;
  }

  update(next: VisualState) {
    const rotated = next.portrait !== this.state.portrait;
    if (rotated) this.orientClusters(next.portrait);
    const changed = next.layoutMode !== this.state.layoutMode || next.neighborhood !== this.state.neighborhood ||
      (rotated && !next.neighborhood && (next.layoutMode === "repo" || next.layoutMode === "group"));
    this.state = next;
    this.edges = this.collectFocusedEdges(next);
    this.directEdges = this.edges?.filter(({ source, target }) =>
      source === next.selectedId || target === next.selectedId) ?? [];
    if (changed) {
      this.elapsed = 0;
      this.transition = { from: this.points.map(({ x, y }) => ({ x, y })), start: performance.now() };
    }
    if (!next.motion && this.transition) {
      this.finish();
    }
    this.schedule();
  }

  private schedule() {
    const { motion, view, searchMatchIds, whatIfActive, edgesMode, cyclesOnly } = this.state;
    const overview = !cyclesOnly && view.visible.size > 1 &&
      (edgesMode !== "all" || this.payload.edges.length <= 120);
    const idle = motion && !searchMatchIds.size && !whatIfActive && (view.anchor !== null || overview);
    if (!this.transition && !idle) {
      this.stop();
    } else if (this.frame === null) {
      this.frame = requestAnimationFrame(this.step);
    }
  }

  private readonly step = (now: number) => {
    this.frame = null;
    if (this.transition) {
      const progress = Math.max(0, Math.min(1, (now - this.transition.start) / 480));
      if (progress === 1) {
        this.finish();
      } else {
        const ease = progress * progress * (3 - 2 * progress);
        const { from } = this.transition;
        this.points.forEach((point, id) => {
          const end = this.target(id);
          point.x = from[id]!.x + (end.x - from[id]!.x) * ease;
          point.y = from[id]!.y + (end.y - from[id]!.y) * ease;
        });
        this.render("moving");
      }
    } else if (now - this.last >= 40) {
      const delta = this.last ? Math.min(80, now - this.last) / 1000 : 0;
      this.elapsed += delta;
      this.last = now;
      const time = this.elapsed;
      const strength = Math.min(1, time / 1.4);
      const blend = 1 - Math.exp(-delta / 0.24);
      const { view, selectedId, hoveredId, neighborhood, layoutMode } = this.state;
      for (const id of view.visible) {
        if (id === hoveredId || id === selectedId) continue;
        const weight = selectedId === null ? 1 : view.direct.has(id) ? 0.78 : view.second.has(id) ? 0.4 : 0.18;
        drift(this.points[id]!, this.target(id), neighborhood ? "radial" : layoutMode, time, strength * weight, blend);
      }
      this.render("idle");
    }
    this.schedule();
  };

  drawSelection(context: CanvasRenderingContext2D, project: (point: Point2D) => Point2D,
    radius: number, palette: ThemePalette, showEdges: boolean) {
    const { selectedId, view, motion, searchMatchIds, whatIfActive } = this.state;
    if (!motion || this.moving || selectedId === null || selectedId !== view.anchor ||
      searchMatchIds.size || whatIfActive) return;
    const center = project(this.points[selectedId]!);
    const pulse = 0.5 - 0.5 * Math.cos(this.elapsed * 2.1);
    context.save();
    context.strokeStyle = palette.reasonExplicit;
    context.lineWidth = 1.6;
    context.globalAlpha = 0.52 - 0.34 * pulse;
    context.beginPath();
    context.arc(center.x, center.y, radius + 4 + 6 * pulse, 0, 2 * Math.PI);
    context.stroke();
    if (showEdges) {
      for (const { edge: { source, target }, progress } of flowMarkers(this.directEdges, this.elapsed)) {
        const outgoing = source === selectedId;
        const other = project(this.points[outgoing ? target : source]!);
        const distance = Math.hypot(other.x - center.x, other.y - center.y);
        if (distance < radius + 32) continue;
        const fraction = (radius + 10 + (outgoing ? progress : 1 - progress) * (distance - radius - 20)) / distance;
        context.globalAlpha = Math.min(1, 6 * progress, 6 * (1 - progress));
        context.fillStyle = view.traceEdges.size > 0 && view.traceEdges.has(source * view.nodeStride + target)
          ? palette.edgeTrace : outgoing ? palette.edgeDep : palette.edgeRev;
        context.strokeStyle = palette.canvasBg;
        context.lineWidth = 1;
        context.beginPath();
        context.arc(center.x + (other.x - center.x) * fraction, center.y + (other.y - center.y) * fraction, 2.6, 0, 2 * Math.PI);
        context.fill();
        context.stroke();
      }
    }
    context.restore();
  }

  private finish() {
    this.transition = null;
    this.last = 0;
    this.points.forEach((point, id) => Object.assign(point, this.target(id)));
    this.render("settled");
  }

  stop() {
    if (this.frame !== null) cancelAnimationFrame(this.frame);
    this.frame = null;
    this.last = 0;
  }
}
