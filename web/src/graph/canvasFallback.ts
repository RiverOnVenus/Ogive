import type {
  ApiNode,
  GraphApiPayload,
  SizeMetricKey,
} from "../types";
import {
  SIM_ROLE_COLORS,
  type ThemePalette,
  getNodeBaseColor,
  getThemePalette,
} from "./colors";
import { nodeRadius } from "./layouts";
import { NodeMotion } from "./motion";
import type {
  GraphViewController,
  SigmaCallbacks,
  VisualState,
} from "./sigmaController";
import { ClickTarget, LabelPlacement } from "./labels";
import { overviewRadius, drawGuides } from "./view";

export class Canvas2DController implements GraphViewController {
  private readonly container: HTMLElement;
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private readonly payload: GraphApiPayload;
  private readonly motion: NodeMotion;
  private readonly callbacks: SigmaCallbacks;
  private state: VisualState;
  private palette: ThemePalette;

  private radii: Float64Array;
  private colors: string[];

  private camX = 0;
  private camY = 0;
  private scale = 0.45;
  private width = 1;
  private height = 1;
  private dpr = 1;

  private dragging = false;
  private readonly labels = new LabelPlacement();
  private readonly clicks = new ClickTarget();
  private dragMoved = false;
  private lastMouseX = 0;
  private lastMouseY = 0;

  private drawPending = false;
  private resizeObserver: ResizeObserver | null = null;

  constructor(
    container: HTMLElement,
    payload: GraphApiPayload,
    initialState: VisualState,
    callbacks: SigmaCallbacks,
  ) {
    this.container = container;
    this.payload = payload;
    this.state = initialState;
    this.palette = getThemePalette(initialState.theme);
    this.motion = new NodeMotion(payload, initialState, (phase) => {
      if (phase === "settled") this.fitView();
      else this.draw();
    });
    this.callbacks = callbacks;

    this.canvas = document.createElement("canvas");
    this.canvas.style.width = "100%";
    this.canvas.style.height = "100%";
    this.canvas.style.display = "block";
    this.canvas.style.cursor = "grab";
    container.innerHTML = "";
    container.appendChild(this.canvas);

    const ctx = this.canvas.getContext("2d");
    if (!ctx) {
      throw new Error("Canvas 2D context is unavailable");
    }
    this.ctx = ctx;

    const n = payload.nodes.length;
    this.radii = new Float64Array(n);
    this.colors = new Array<string>(n);

    for (const node of payload.nodes) {
      this.colors[node.id] = getNodeBaseColor(node, initialState.colorMode, initialState.theme);
    }

    this.recomputeRadii(initialState.sizeMetric);
    this.syncSize();
    this.fitView();
    this.bindEvents();
    this.motion.update(initialState);

    if (typeof ResizeObserver !== "undefined") {
      this.resizeObserver = new ResizeObserver(() => {
        this.syncSize();
        this.scheduleDraw();
      });
      this.resizeObserver.observe(container);
    }
  }

  private syncSize(): void {
    const rect = this.container.getBoundingClientRect();
    this.width = Math.max(1, Math.floor(rect.width));
    this.height = Math.max(1, Math.floor(rect.height));
    this.dpr = window.devicePixelRatio || 1;
    this.canvas.width = Math.floor(this.width * this.dpr);
    this.canvas.height = Math.floor(this.height * this.dpr);
  }

  private bindEvents(): void {
    this.canvas.addEventListener("mousedown", this.onMouseDown);
    window.addEventListener("mousemove", this.onMouseMove);
    window.addEventListener("mouseup", this.onMouseUp);
    this.canvas.addEventListener("wheel", this.onWheel, { passive: false });
  }

  private readonly onMouseDown = (ev: MouseEvent): void => {
    this.dragging = true;
    this.dragMoved = false;
    this.lastMouseX = ev.clientX;
    this.lastMouseY = ev.clientY;
    this.canvas.style.cursor = "grabbing";
  };

  private readonly onMouseMove = (ev: MouseEvent): void => {
    if (this.dragging) {
      const dx = ev.clientX - this.lastMouseX;
      const dy = ev.clientY - this.lastMouseY;
      if (!this.dragMoved && Math.hypot(dx, dy) < 3) return;
      this.dragMoved = true;
      this.lastMouseX = ev.clientX;
      this.lastMouseY = ev.clientY;
      this.camX -= dx / this.scale;
      this.camY += dy / this.scale;
      this.scheduleDraw();
      return;
    }

    const hit = this.hitTest(ev.clientX, ev.clientY);
    this.canvas.style.cursor = hit !== null ? "pointer" : "grab";
    if (hit !== this.state.hoveredId) {
      this.callbacks.onHoverNode({ id: hit, x: ev.clientX, y: ev.clientY });
    }
  };

  private readonly onMouseUp = (ev: MouseEvent): void => {
    if (!this.dragging) {
      return;
    }
    this.dragging = false;
    this.canvas.style.cursor = "grab";
    if (!this.dragMoved) {
      const hit = this.hitTest(ev.clientX, ev.clientY);
      const target = this.clicks.select(hit, ev.clientX, ev.clientY, ev.detail === 2);
      if (target.double && target.id !== null) this.callbacks.onDoubleClickNode(target.id);
      else this.callbacks.onSelectNode(target.id, ev.shiftKey);
    }
  };

  private readonly onWheel = (ev: WheelEvent): void => {
    ev.preventDefault();
    const rect = this.canvas.getBoundingClientRect();
    const sx = ev.clientX - rect.left;
    const sy = ev.clientY - rect.top;
    const beforeX = this.screenToWorldX(sx);
    const beforeY = this.screenToWorldY(sy);

    const factor = ev.deltaY < 0 ? 1.18 : 1 / 1.18;
    this.scale = Math.max(0.08, Math.min(18, this.scale * factor));

    this.camX = beforeX - (sx - this.width * 0.5) / this.scale;
    this.camY = beforeY + (sy - this.height * 0.5) / this.scale;
    this.scheduleDraw();
  };

  private worldToScreenX(wx: number): number {
    return (wx - this.camX) * this.scale + this.width * 0.5;
  }

  private worldToScreenY(wy: number): number {
    return -(wy - this.camY) * this.scale + this.height * 0.5;
  }

  private screenToWorldX(sx: number): number {
    return (sx - this.width * 0.5) / this.scale + this.camX;
  }

  private screenToWorldY(sy: number): number {
    return -(sy - this.height * 0.5) / this.scale + this.camY;
  }

  private hitTest(clientX: number, clientY: number): number | null {
    const rect = this.canvas.getBoundingClientRect();
    const sx = clientX - rect.left;
    const sy = clientY - rect.top;
    if (sx < 0 || sy < 0 || sx > rect.width || sy > rect.height) {
      return null;
    }

    const label = this.labels.hit(sx, sy);
    if (label !== null) return label;
    let bestId: number | null = null;
    let bestDistSq = Infinity;
    for (const node of this.payload.nodes) {
      if (!this.state.view.visible.has(node.id)) {
        continue;
      }
      const point = this.motion.points[node.id]!;
      const nx = this.worldToScreenX(point.x);
      const ny = this.worldToScreenY(point.y);
      const r = Math.max(8, (this.radii[node.id] ?? 4) + 2);
      const dx = sx - nx;
      const dy = sy - ny;
      const d2 = dx * dx + dy * dy;
      if (d2 <= r * r && d2 < bestDistSq) {
        bestDistSq = d2;
        bestId = node.id;
      }
    }
    return bestId;
  }

  private recomputeRadii(metric: SizeMetricKey): void {
    let maxVal = 1;
    for (const node of this.payload.nodes) {
      const v = node.metrics[metric];
      if (v > maxVal) {
        maxVal = v;
      }
    }
    for (const node of this.payload.nodes) {
      this.radii[node.id] = nodeRadius(node, metric, maxVal);
    }
  }

  private scheduleDraw(): void {
    if (this.drawPending) {
      return;
    }
    this.drawPending = true;
    requestAnimationFrame(() => {
      this.drawPending = false;
      this.draw();
    });
  }

  private draw(): void {
    const ctx = this.ctx;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.clearRect(0, 0, this.width, this.height);

    const { visible, roles, traceNodes, traceEdges, nodeStride } = this.state.view;
    const hasWhatIf = roles.size > 0;
    const hasSearch = this.state.searchMatchIds.size > 0;
    const { anchor, direct, second, suppress, secondaryEdge } = this.state.view;

    if (this.state.edgesMode !== "off" && (this.state.edgesMode === "all" || hasWhatIf ||
      hasSearch || anchor !== null || this.state.cyclesOnly || this.payload.edges.length <= 120)) {
      const edgeBatches = new Map<string, { color: string; lw: number; coords: number[] }>();
      const arrows: Array<{ x1: number; y1: number; x2: number; y2: number; offset: number; color: string }> = [];

      for (const edge of this.motion.edges ?? this.payload.edges) {
        if (edge.kind === "optdepends" && !this.state.showOptEdges) {
          continue;
        }
        if (!this.state.neighborhood && this.state.cyclesOnly && !edge.is_cycle) {
          continue;
        }
        if (!visible.has(edge.source) || !visible.has(edge.target)) {
          continue;
        }

        let color: string | null = null;
        let lw = 0.6;
        let withArrow = false;

        const traced = traceEdges.size > 0 && traceEdges.has(edge.source * nodeStride + edge.target);
        if (!hasWhatIf && !traced && suppress(edge.source, edge.target)) continue;
        if (hasWhatIf) {
          const sr = roles.get(edge.source);
          const tr = roles.get(edge.target);
          if (sr !== undefined && tr !== undefined) {
            color =
              tr === "reclaimed_dep"
                ? this.palette.edgeSimReclaim
                : tr === "blocked_dep"
                  ? this.palette.edgeSimBlocker
                  : this.palette.edgeSimRemove;
            lw = 1.6;
            withArrow = true;
          }
        } else if (hasSearch) {
          if (
            this.state.searchMatchIds.has(edge.source) ||
            this.state.searchMatchIds.has(edge.target)
          ) {
            color = this.palette.edgeDep;
            lw = 1.1;
            withArrow = true;
          }
        } else if (anchor !== null) {
          if (traced) {
            color = this.palette.edgeTrace;
            lw = 2.0;
            withArrow = true;
          } else if (edge.source === anchor) {
            color = this.palette.edgeDep;
            lw = 1.6;
            withArrow = true;
          } else if (edge.target === anchor) {
            color = this.palette.edgeRev;
            lw = 1.5;
            withArrow = true;
          } else if (secondaryEdge(edge.source, edge.target)) {
            color = second.size > 120 ? this.palette.edgeDense : this.palette.edgeDefault;
            withArrow = true;
          }
        } else if (this.state.edgesMode === "all" || this.state.cyclesOnly || this.payload.edges.length <= 120) {
          color = edge.is_cycle
            ? this.palette.edgeCycle
            : edge.kind === "optdepends"
              ? this.palette.edgeOptional
              : this.palette.edgeDefault;
          lw = edge.is_cycle ? 1.4 : 0.5;
        }

        if (color === null) {
          continue;
        }

        const source = this.motion.points[edge.source]!;
        const target = this.motion.points[edge.target]!;
        const x1 = this.worldToScreenX(source.x);
        const y1 = this.worldToScreenY(source.y);
        const x2 = this.worldToScreenX(target.x);
        const y2 = this.worldToScreenY(target.y);

        const batchKey = `${color}|${lw}`;
        let batch = edgeBatches.get(batchKey);
        if (!batch) {
          batch = { color, lw, coords: [] };
          edgeBatches.set(batchKey, batch);
        }
        batch.coords.push(x1, y1, x2, y2);

        if (withArrow) {
          arrows.push({ x1, y1, x2, y2, offset: (this.radii[edge.target] ?? 4) + 3, color });
        }
      }

      for (const batch of edgeBatches.values()) {
        ctx.strokeStyle = batch.color;
        ctx.lineWidth = batch.lw;
        ctx.beginPath();
        const coords = batch.coords;
        for (let i = 0; i < coords.length; i += 4) {
          ctx.moveTo(coords[i]!, coords[i + 1]!);
          ctx.lineTo(coords[i + 2]!, coords[i + 3]!);
        }
        ctx.stroke();
      }
      for (const arrow of arrows) {
        drawArrowhead(ctx, arrow.x1, arrow.y1, arrow.x2, arrow.y2, arrow.offset, arrow.color);
      }
    }

    ctx.font = "11px ui-sans-serif, system-ui, sans-serif";
    ctx.textBaseline = "middle";
    const labelsToDraw: Array<{ node: ApiNode; x: number; y: number; r: number }> = [];
    const nodeBatches = new Map<string, number[]>();
    let selectedRadius = 0;

    for (const node of this.payload.nodes) {
      if (!visible.has(node.id)) {
        continue;
      }

      const point = this.motion.points[node.id]!;
      const sx = this.worldToScreenX(point.x);
      const sy = this.worldToScreenY(point.y);
      if (sx < -30 || sy < -30 || sx > this.width + 30 || sy > this.height + 30) {
        continue;
      }

      let color = this.colors[node.id] ?? "#4f46e5";
      let r = this.radii[node.id] ?? 3;
      if (this.state.neighborhood) r = Math.max(this.state.neighborhood.size < 60 ? 7 : 3, r);
      else if (visible.size > 60) r = overviewRadius(r, this.state.layoutMode, this.width);
      const clustered = this.state.layoutMode === "repo" || this.state.layoutMode === "group";
      let showLabel = (!clustered && (this.radii[node.id] ?? 0) >= (this.state.layoutMode === "radial" ? 8.2 : 9.2))
        || this.scale >= 1.35 || visible.size <= 60;

      if (hasWhatIf) {
        const role = roles.get(node.id);
        if (role !== undefined) {
          color = SIM_ROLE_COLORS[role];
          r *= role === "target" ? 1.3 : 1.15;
          showLabel = role === "target" || role === "blocked_target";
        } else {
          color = this.palette.dimmedNode;
          showLabel = false;
        }
      } else if (hasSearch) {
        if (this.state.searchMatchIds.has(node.id)) {
          r *= 1.25;
          showLabel = true;
        } else {
          color = this.palette.dimmedNode;
          showLabel = false;
        }
      } else if (anchor !== null) {
        const isAnchor = node.id === anchor || node.id === this.state.selectedId;
        const inNbr = direct.has(node.id);
        const inTrace = traceNodes.size > 0 && traceNodes.has(node.id);
        if (isAnchor) {
          r = Math.max(7, r * 1.3);
          showLabel = true;
        } else if (inNbr || inTrace) {
          showLabel = direct.size <= 28 && (!inTrace || traceNodes.size <= 28);
        } else if (second.has(node.id)) {
          color = this.palette.secondHop;
          showLabel = direct.size + second.size <= 20;
        } else {
          color = this.palette.dimmedNode;
          showLabel = false;
        }
      }

      if (node.id === this.state.selectedId) selectedRadius = r;
      let batch = nodeBatches.get(color);
      if (!batch) {
        batch = [];
        nodeBatches.set(color, batch);
      }
      batch.push(sx, sy, r);

      if ((showLabel || (this.state.neighborhood && this.state.neighborhood.size < 20)) && labelsToDraw.length < 60) {
        labelsToDraw.push({ node, x: sx, y: sy, r });
      }
    }

    const twoPi = Math.PI * 2;
    for (const [color, coords] of nodeBatches) {
      ctx.fillStyle = color;
      ctx.beginPath();
      for (let i = 0; i < coords.length; i += 3) {
        const x = coords[i]!;
        const y = coords[i + 1]!;
        const r = coords[i + 2]!;
        ctx.moveTo(x + r, y);
        ctx.arc(x, y, r, 0, twoPi);
      }
      ctx.fill();
    }

    if (selectedRadius) {
      this.motion.drawSelection(ctx,
        (point) => ({ x: this.worldToScreenX(point.x), y: this.worldToScreenY(point.y) }),
        selectedRadius, this.palette, true);
    }
    this.labels.clear();
    ctx.fillStyle = this.palette.labelColor;
    for (const lbl of labelsToDraw) {
      const width = ctx.measureText(lbl.node.name).width;
      const left = this.labels.place(lbl.x, lbl.y, lbl.r, width, this.width);
      if (left === null) continue;
      this.labels.record(lbl.node.id, left, lbl.y, width);
      ctx.fillText(lbl.node.name, left, lbl.y);
    }
    if (!this.state.neighborhood && !this.motion.moving) {
      drawGuides(ctx, this.payload.nodes, this.state.layoutMode, this.state.view.visible,
        this.motion.layouts[this.state.layoutMode],
        (point) => ({ x: this.worldToScreenX(point.x), y: this.worldToScreenY(point.y) }),
        this.state.ungrouped, this.palette);
    }
  }

  public updateState(next: VisualState): void {
    const prev = this.state;
    this.state = next;

    if (prev.theme !== next.theme) {
      this.palette = getThemePalette(next.theme);
    }
    if (prev.sizeMetric !== next.sizeMetric) {
      this.recomputeRadii(next.sizeMetric);
    }
    if (prev.colorMode !== next.colorMode || prev.theme !== next.theme) {
      for (const node of this.payload.nodes) {
        this.colors[node.id] = getNodeBaseColor(node, next.colorMode, next.theme);
      }
    }
    this.motion.update(next);
    this.scheduleDraw();
  }

  public focusNode(id: number): void {
    if (this.state.neighborhood) return;
    this.camX = this.motion.points[id]?.x ?? 0;
    this.camY = this.motion.points[id]?.y ?? 0;
    this.scale = Math.max(this.scale, 1.4);
    this.scheduleDraw();
  }

  public zoomIn(): void {
    this.scale = Math.min(18, this.scale * 1.45);
    this.scheduleDraw();
  }

  public zoomOut(): void {
    this.scale = Math.max(0.08, this.scale / 1.45);
    this.scheduleDraw();
  }

  public fitView(): void {
    if (!this.state.view.visible.size) {
      return;
    }
    if (this.state.neighborhood) {
      this.camX = 0;
      this.camY = 0;
      this.scale = Math.min(this.width, this.height) / 2050;
      this.scheduleDraw();
      return;
    }
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    for (const id of this.state.view.visible) {
      const { x, y } = this.motion.points[id]!;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
    this.camX = (minX + maxX) * 0.5;
    this.camY = (minY + maxY) * 0.5;
    const spanX = Math.max(100, maxX - minX);
    const spanY = Math.max(100, maxY - minY);
    const available = Math.max(this.height * 0.65, this.height - 128);
    this.scale = Math.min((this.width * 0.88) / spanX, Math.min(available, this.height * 0.86) / spanY);
    this.scheduleDraw();
  }

  public destroy(): void {
    this.motion.stop();
    this.resizeObserver?.disconnect();
    this.canvas.removeEventListener("mousedown", this.onMouseDown);
    window.removeEventListener("mousemove", this.onMouseMove);
    window.removeEventListener("mouseup", this.onMouseUp);
    this.canvas.removeEventListener("wheel", this.onWheel);
    this.container.innerHTML = "";
  }
}

function drawArrowhead(
  ctx: CanvasRenderingContext2D,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  offset: number,
  color: string,
): void {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const len = Math.hypot(dx, dy);
  if (len < offset + 6) {
    return;
  }
  const ux = dx / len;
  const uy = dy / len;
  const tipX = x2 - ux * offset;
  const tipY = y2 - uy * offset;
  const size = 6;
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(tipX, tipY);
  ctx.lineTo(tipX - ux * size - uy * (size * 0.55), tipY - uy * size + ux * (size * 0.55));
  ctx.lineTo(tipX - ux * size + uy * (size * 0.55), tipY - uy * size - ux * (size * 0.55));
  ctx.closePath();
  ctx.fill();
}
