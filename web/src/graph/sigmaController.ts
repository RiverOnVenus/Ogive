import { DirectedGraph } from "graphology";
import Sigma from "sigma";
import type { EdgeDisplayData, MouseCoords, NodeDisplayData } from "sigma/types";
import type {
  ColorMode,
  EdgeDisplayMode,
  GraphApiPayload,
  LayoutMode,
  Point2D,
  SizeMetricKey,
  ThemeMode,
} from "../types";
import {
  SIM_ROLE_COLORS,
  type ThemePalette,
  getNodeBaseColor,
  getThemePalette,
} from "./colors";
import { nodeRadius } from "./layouts";
import { NodeMotion } from "./motion";
import { ClickTarget, LabelPlacement } from "./labels";
import { overviewRadius, drawGuides, type graphView } from "./view";

export interface VisualState {
  motion: boolean;
  portrait: boolean;
  neighborhood: Map<number, Point2D> | null;
  theme: ThemeMode;
  layoutMode: LayoutMode;
  sizeMetric: SizeMetricKey;
  colorMode: ColorMode;
  edgesMode: EdgeDisplayMode;
  showOptEdges: boolean;
  cyclesOnly: boolean;
  view: ReturnType<typeof graphView>;
  ungrouped: string;
  selectedId: number | null;
  hoveredId: number | null;
  searchMatchIds: Set<number>;
  whatIfActive: boolean;
}

export interface HoverEvent {
  id: number | null;
  x: number;
  y: number;
}

export interface SigmaCallbacks {
  onSelectNode: (id: number | null, shiftKey: boolean) => void;
  onDoubleClickNode: (id: number) => void;
  onHoverNode: (ev: HoverEvent) => void;
}

export interface GraphViewController {
  updateState: (next: VisualState) => void;
  focusNode: (id: number) => void;
  zoomIn: () => void;
  zoomOut: () => void;
  fitView: () => void;
  destroy: () => void;
}

interface NodeAttrs {
  id: number;
  label: string;
  x: number;
  y: number;
  size: number;
  color: string;
}

interface EdgeAttrs {
  srcId: number;
  tgtId: number;
  kind: "depends" | "optdepends";
  isCycle: boolean;
  color: string;
  size: number;
}

export class SigmaController implements GraphViewController {
  private readonly container: HTMLElement;
  private readonly graph: DirectedGraph<NodeAttrs, EdgeAttrs>;
  private readonly sigma: Sigma<NodeAttrs, EdgeAttrs>;
  private readonly payload: GraphApiPayload;
  private readonly motion: NodeMotion;
  private movingEdges: string[] = [];
  private state: VisualState;
  private palette: ThemePalette;
  private containerWidth: number;
  private readonly resize: ResizeObserver;

  constructor(
    container: HTMLElement,
    payload: GraphApiPayload,
    initialState: VisualState,
    callbacks: SigmaCallbacks,
  ) {
    this.container = container;
    this.containerWidth = container.clientWidth || 1000;
    this.payload = payload;
    this.state = initialState;
    this.palette = getThemePalette(initialState.theme);
    this.graph = new DirectedGraph<NodeAttrs, EdgeAttrs>();
    const nodes = payload.nodes.map(({ id }) => String(id));
    this.motion = new NodeMotion(payload, initialState, (phase) => {
      if (phase === "settled") {
        this.sigma.refresh();
        this.fitView();
        return;
      }
      this.sigma.refresh({
        partialGraph: { nodes, edges: this.movingEdges },
        skipIndexation: phase === "idle" && payload.edges.length > 120,
      });
    });
    this.populateGraph(initialState);

    const labels = new LabelPlacement();
    this.sigma = new Sigma(this.graph, container, {
      renderEdgeLabels: false,
      hideEdgesOnMove: payload.edges.length > 4000,
      hideLabelsOnMove: false,
      labelRenderedSizeThreshold: 7,
      labelDensity: 1,
      defaultDrawNodeLabel: (context, data) => {
        if (!data.label || data.highlighted) return;
        context.save();
        context.font = "12px system-ui, sans-serif";
        context.textBaseline = "middle";
        const width = context.measureText(data.label).width;
        const left = labels.place(data.x, data.y, data.size, width, this.container.clientWidth);
        if (left === null) {
          context.restore();
          return;
        }
        context.strokeStyle = this.palette.canvasBg;
        context.lineWidth = 3;
        context.lineJoin = "round";
        context.strokeText(data.label, left, data.y);
        context.fillStyle = this.palette.labelColor;
        context.fillText(data.label, left, data.y);
        labels.record(Number(data.key), left, data.y, width);
        context.restore();
      },
      labelSize: 12,
      labelFont: "system-ui, sans-serif",
      defaultDrawNodeHover: (context, data) => {
        context.save();
        context.strokeStyle = this.palette.canvasBg;
        context.lineWidth = 3;
        context.beginPath();
        context.arc(data.x, data.y, data.size + 1, 0, 2 * Math.PI);
        context.stroke();
        if (data.label) {
          context.font = "600 12px system-ui, sans-serif";
          context.textBaseline = "middle";
          const width = context.measureText(data.label).width;
          const left = data.x + data.size + width + 14 > this.container.clientWidth
            ? data.x - data.size - width - 9 : data.x + data.size + 9;
          context.fillStyle = this.palette.canvasBg;
          context.fillRect(left - 4, data.y - 10, width + 8, 20);
          context.fillStyle = this.palette.labelColor;
          context.fillText(data.label, left, data.y);
          labels.record(Number(data.key), left, data.y, width);
        }
        context.restore();
      },
      stagePadding: 48,
      labelGridCellSize: 100,
      labelColor: { color: this.palette.labelColor },
      defaultEdgeType: "line",
      minCameraRatio: 0.04,
      maxCameraRatio: 4,
      doubleClickTimeout: 350,
      zIndex: true,
    });

    this.sigma.on("beforeRender", () => labels.clear());
    this.sigma.on("afterRender", () => {
      if (this.motion.moving) return;
      const context = this.sigma.getCanvases().labels?.getContext("2d");
      if (!context) return;
      const project = (point: Point2D) => this.sigma.graphToViewport(point);
      if (this.state.selectedId !== null) {
        const node = this.sigma.getNodeDisplayData(String(this.state.selectedId));
        const mouse = this.sigma.getMouseCaptor();
        const moving = this.sigma.getCamera().isAnimated() || mouse.isMoving || mouse.draggedEvents || mouse.currentWheelDirection;
        if (node && !node.hidden) {
          context.save();
          context.globalCompositeOperation = "destination-over";
          this.motion.drawSelection(context, project, this.sigma.scaleSize(node.size), this.palette,
            !moving || !this.sigma.getSetting("hideEdgesOnMove"));
          context.restore();
        }
      }
      if (!this.state.neighborhood) drawGuides(context, this.payload.nodes, this.state.layoutMode,
        this.state.view.visible, this.motion.layouts[this.state.layoutMode],
        project, this.state.ungrouped, this.palette);
    });
    this.installReducers();
    this.resize = new ResizeObserver(() => {
      this.containerWidth = this.container.clientWidth || 1000;
      this.sigma.refresh();
    });
    this.resize.observe(container);
    this.updateMotion(initialState);

    const clicks = new ClickTarget();
    const select = (event: MouseCoords, node: number | null, double: boolean) => {
      const { x, y } = event;
      const hit = labels.hit(x, y) ?? node ?? this.nearestNode(x, y);
      const target = clicks.select(hit, x, y, double);
      if (double && target.id === null) return;
      event.preventSigmaDefault();
      if (target.double && target.id !== null) callbacks.onDoubleClickNode(target.id);
      else callbacks.onSelectNode(target.id, event.original.shiftKey);
    };
    this.sigma.on("clickNode", ({ node, event }) => select(event, Number(node), false));
    this.sigma.on("clickStage", ({ event }) => select(event, null, false));
    this.sigma.on("doubleClickNode", ({ node, event }) => select(event, Number(node), true));
    this.sigma.on("doubleClickStage", ({ event }) => select(event, null, true));
    let hoveredDot: number | null = null;
    this.sigma.on("enterNode", ({ node }) => { hoveredDot = Number(node); });
    this.sigma.on("leaveNode", () => { hoveredDot = null; });
    this.sigma.getMouseCaptor().on("mousemove", (event) => {
      const id = labels.hit(event.x, event.y) ?? hoveredDot;
      container.style.cursor = id !== null ? "pointer" : "grab";
      if (id === this.state.hoveredId) return;
      const rect = container.getBoundingClientRect();
      callbacks.onHoverNode({
        id,
        x: rect.left + event.x,
        y: rect.top + event.y,
      });
    });
    this.sigma.on("leaveStage", () => {
      hoveredDot = null;
      this.container.style.cursor = "grab";
      callbacks.onHoverNode({ id: null, x: 0, y: 0 });
    });
  }

  private nearestNode(x: number, y: number): number | null {
    let closest: number | null = null;
    let distance = 8;
    for (const node of this.payload.nodes) {
      const data = this.sigma.getNodeDisplayData(String(node.id));
      if (!data || data.hidden) continue;
      const point = this.sigma.framedGraphToViewport(data);
      const delta = Math.hypot(point.x - x, point.y - y);
      if (delta < distance) {
        closest = node.id;
        distance = delta;
      }
    }
    return closest;
  }

  private populateGraph(state: VisualState): void {
    const maxVal = this.maxMetricValue(state.sizeMetric);
    for (const node of this.payload.nodes) {
      this.graph.addNode(String(node.id), Object.assign(this.motion.points[node.id]!, {
        id: node.id,
        label: node.name,
        size: nodeRadius(node, state.sizeMetric, maxVal),
        color: getNodeBaseColor(node, state.colorMode, state.theme),
      }));
    }

    for (let i = 0; i < this.payload.edges.length; i += 1) {
      const edge = this.payload.edges[i]!;
      const srcKey = String(edge.source);
      const tgtKey = String(edge.target);
      if (this.graph.hasDirectedEdge(srcKey, tgtKey)) {
        continue;
      }
      this.graph.addDirectedEdgeWithKey(`e${i}`, srcKey, tgtKey, {
        srcId: edge.source,
        tgtId: edge.target,
        kind: edge.kind,
        isCycle: edge.is_cycle,
        color: edge.is_cycle
          ? this.palette.edgeCycle
          : edge.kind === "optdepends"
            ? this.palette.edgeOptional
            : this.palette.edgeDefault,
        size: edge.is_cycle ? 1.4 : 0.5,
      });
    }
  }

  private maxMetricValue(metric: SizeMetricKey): number {
    let maxVal = 1;
    for (const node of this.payload.nodes) {
      const v = node.metrics[metric];
      if (v > maxVal) {
        maxVal = v;
      }
    }
    return maxVal;
  }

  private installReducers(): void {
    this.sigma.setSetting("nodeReducer", (_nodeKey, data): Partial<NodeDisplayData> => {
      const id = data.id;
      const { visible, roles, traceNodes } = this.state.view;
      if (!visible.has(id)) {
        return { ...data, hidden: true };
      }

      const res: Partial<NodeDisplayData> = { ...data, zIndex: 0 };
      const clustered = !this.state.neighborhood && (this.state.layoutMode === "repo" || this.state.layoutMode === "group");
      if (!this.state.neighborhood && visible.size > 60) {
        res.size = overviewRadius(data.size, this.state.layoutMode, this.containerWidth);
      }
      if (!this.state.neighborhood && this.state.selectedId === null && this.state.hoveredId === null
        && !this.state.whatIfActive && !this.state.searchMatchIds.size) {
        res.forceLabel = (!clustered && data.size >= (this.state.layoutMode === "radial" ? 8.4 : 9.2)) || visible.size <= 60;
      }
      if (this.state.neighborhood) res.size = Math.max(this.state.neighborhood.size < 60 ? 7 : 3, data.size);
      if (this.state.neighborhood && this.state.neighborhood.size < 20) res.forceLabel = true;

      if (roles.size > 0) {
        const role = roles.get(id);
        if (role !== undefined) {
          res.color = SIM_ROLE_COLORS[role];
          res.size = (data.size ?? 5) * (role === "target" ? 1.35 : 1.15);
          res.forceLabel = role === "target" || role === "blocked_target";
          res.zIndex = 2;
        } else {
          res.color = this.palette.dimmedNode;
          res.label = "";
        }
        return res;
      }

      if (this.state.searchMatchIds.size > 0) {
        if (this.state.searchMatchIds.has(id)) {
          res.highlighted = true;
          res.forceLabel = true;
          res.zIndex = 2;
        } else {
          res.color = this.palette.dimmedNode;
          res.label = "";
        }
        return res;
      }

      const { anchor, direct, second } = this.state.view;
      if (anchor !== null) {
        const isAnchor = id === anchor;
        const isSelected = id === this.state.selectedId;
        const inNeighborhood = direct.has(id);
        const inTrace = traceNodes.size > 0 && traceNodes.has(id);

        if (isAnchor || isSelected) {
          res.highlighted = true;
          res.forceLabel = true;
          res.size = Math.max(7, data.size * 1.3);
          res.zIndex = 3;
        } else if (inNeighborhood || inTrace) {
          res.forceLabel = direct.size <= 28 && (!inTrace || traceNodes.size <= 28);
          res.zIndex = 1;
        } else if (second.has(id)) {
          res.color = this.palette.secondHop;
          res.forceLabel = direct.size + second.size <= 20;
        } else {
          res.color = this.palette.dimmedNode;
          res.label = "";
        }
      }

      return res;
    });

    this.sigma.setSetting("edgeReducer", (_edgeKey, data): Partial<EdgeDisplayData> => {
      if (this.state.edgesMode === "off") {
        return { ...data, hidden: true };
      }

      if (data.kind === "optdepends" && !this.state.showOptEdges) {
        return { ...data, hidden: true };
      }
      if (!this.state.neighborhood && this.state.cyclesOnly && !data.isCycle) {
        return { ...data, hidden: true };
      }

      const srcId = data.srcId;
      const tgtId = data.tgtId;
      const { visible, roles, traceEdges, nodeStride } = this.state.view;
      if (!visible.has(srcId) || !visible.has(tgtId)) {
        return { ...data, hidden: true };
      }

      // 1. What-if overlay edges (always directional arrows).
      if (roles.size > 0) {
        const srcRole = roles.get(srcId);
        const tgtRole = roles.get(tgtId);
        if (srcRole !== undefined && tgtRole !== undefined) {
          const color =
            tgtRole === "reclaimed_dep"
              ? this.palette.edgeSimReclaim
              : tgtRole === "blocked_dep"
                ? this.palette.edgeSimBlocker
                : this.palette.edgeSimRemove;
          return { ...data, type: "arrow", color, size: 1.8, zIndex: 2 };
        }
        return { ...data, hidden: true };
      }

      const traced = traceEdges.size > 0 && traceEdges.has(srcId * nodeStride + tgtId);
      if (!traced && this.state.view.suppress(srcId, tgtId)) return { ...data, hidden: true };

      // 2. Search highlight edges.
      if (this.state.searchMatchIds.size > 0) {
        if (this.state.searchMatchIds.has(srcId) || this.state.searchMatchIds.has(tgtId)) {
          return { ...data, type: "arrow", color: this.palette.edgeDep, size: 1.2 };
        }
        return { ...data, hidden: true };
      }

      // 3. Focused (hovered or selected) edges with clear directional arrows.
      const { anchor, secondaryEdge } = this.state.view;
      if (anchor !== null) {
        if (traced) {
          return { ...data, type: "arrow", color: this.palette.edgeTrace, size: 2.4, zIndex: 3 };
        }
        if (srcId === anchor) {
          return { ...data, type: "arrow", color: this.palette.edgeDep, size: 1.8, zIndex: 2 };
        }
        if (tgtId === anchor) {
          return { ...data, type: "arrow", color: this.palette.edgeRev, size: 1.6, zIndex: 2 };
        }
        if (secondaryEdge(srcId, tgtId)) {
          const color = this.state.view.second.size > 120 ? this.palette.edgeDense : this.palette.edgeDefault;
          return { ...data, type: "arrow", color, size: 0.8 };
        }
        return { ...data, hidden: true };
      }

      // 4. Overview mode: hide dense background edges when edgesMode === "focus" (except cycles view).
      if (this.state.edgesMode === "focus" && !this.state.cyclesOnly && this.payload.edges.length > 120) {
        return { ...data, hidden: true };
      }

      return {
        ...data,
        color: data.isCycle
          ? this.palette.edgeCycle
          : data.kind === "optdepends"
            ? this.palette.edgeOptional
            : this.palette.edgeDefault,
        size: data.isCycle ? 1.5 : 0.45,
      };
    });
  }

  private updateMotion(next: VisualState) {
    this.motion.update(next);
    this.movingEdges = this.motion.edges?.flatMap(({ source, target }) =>
      this.graph.directedEdge(source, target) ?? []) ?? [];
  }

  public updateState(next: VisualState): void {
    const prev = this.state;
    this.state = next;

    if (prev.theme !== next.theme) {
      this.palette = getThemePalette(next.theme);
      this.sigma.setSetting("labelColor", { color: this.palette.labelColor });
    }

    if (prev.sizeMetric !== next.sizeMetric) {
      const maxVal = this.maxMetricValue(next.sizeMetric);
      for (const node of this.payload.nodes) {
        this.graph.setNodeAttribute(
          String(node.id),
          "size",
          nodeRadius(node, next.sizeMetric, maxVal),
        );
      }
    }

    if (prev.colorMode !== next.colorMode || prev.theme !== next.theme) {
      for (const node of this.payload.nodes) {
        this.graph.setNodeAttribute(
          String(node.id),
          "color",
          getNodeBaseColor(node, next.colorMode, next.theme),
        );
      }
    }

    if (prev.neighborhood !== next.neighborhood) {
      this.sigma.setCustomBBox(next.neighborhood ? { x: [-960, 960], y: [-960, 960] } : null);
      this.sigma.getCamera().setState({ x: 0.5, y: 0.5, ratio: 1, angle: 0 });
    }
    this.updateMotion(next);
    this.sigma.refresh({ skipIndexation: prev.layoutMode === next.layoutMode && prev.neighborhood === next.neighborhood });
  }

  public focusNode(id: number): void {
    if (this.state.neighborhood) return;
    const pos = this.sigma.getNodeDisplayData(String(id));
    if (!pos) {
      return;
    }
    const camera = this.sigma.getCamera();
    const target = { x: pos.x, y: pos.y, ratio: 0.24 };
    if (this.state.motion) void camera.animate(target, { duration: 280 });
    else camera.setState(target);
  }

  public zoomIn(): void {
    const camera = this.sigma.getCamera();
    if (this.state.motion) void camera.animatedZoom({ factor: 1.5, duration: 180 });
    else camera.setState({ ratio: camera.ratio / 1.5 });
  }

  public zoomOut(): void {
    const camera = this.sigma.getCamera();
    if (this.state.motion) void camera.animatedUnzoom({ factor: 1.5, duration: 180 });
    else camera.setState({ ratio: camera.ratio * 1.5 });
  }

  public fitView(): void {
    const camera = this.sigma.getCamera();
    const { visible } = this.state.view;
    if (this.state.neighborhood || !visible.size || visible.size === this.payload.nodes.length) {
      if (this.state.motion) void camera.animatedReset({ duration: 240 });
      else camera.setState({ x: 0.5, y: 0.5, ratio: 1, angle: 0 });
      return;
    }
    let left = Infinity;
    let right = -Infinity;
    let bottom = Infinity;
    let top = -Infinity;
    for (const id of visible) {
      const point = this.sigma.getNodeDisplayData(String(id));
      if (!point) continue;
      left = Math.min(left, point.x);
      right = Math.max(right, point.x);
      bottom = Math.min(bottom, point.y);
      top = Math.max(top, point.y);
    }
    if (!Number.isFinite(left)) return;
    const ratio = Math.min(1, Math.max(0.16, (right - left) * 1.15, (top - bottom) * 1.15));
    const target = { x: (left + right) / 2, y: (bottom + top) / 2, angle: 0, ratio };
    if (this.state.motion) void camera.animate(target, { duration: 240 });
    else camera.setState(target);
  }

  public destroy(): void {
    this.resize.disconnect();
    this.motion.stop();
    this.sigma.kill();
  }
}
