import type { ApiNode, GraphApiPayload, Point2D, SizeMetricKey } from "../types";
import type { GraphIndex } from "./whatif";

export function nodeRadius(node: ApiNode, metric: SizeMetricKey, maximum: number): number {
  return 2.1 + 8.9 * Math.pow(node.metrics[metric] / maximum, 0.36);
}

export function neighborhood(index: GraphIndex, root: number, depth: 1 | 2, optional: boolean, hidden: ReadonlySet<number>) {
  const points = new Map<number, Point2D>([[root, { x: 0, y: 0 }]]);
  const lists = [index.hardRevDeps, index.hardDeps];
  if (optional) lists.push(index.optRevDeps, index.optDeps);
  let frontier = [root];
  for (let layer = 1; layer <= depth; layer += 1) {
    const next = new Set<number>();
    for (const source of frontier) {
      for (const list of lists) {
        for (const target of list[source] ?? []) {
          if (!points.has(target) && !hidden.has(target)) next.add(target);
        }
      }
    }
    frontier = [...next];
    const outer = 760 * layer / depth;
    if (!frontier.length) break;
    const rings = Math.ceil(frontier.length / (outer * 0.12));
    const perRing = Math.ceil(frontier.length / rings);
    frontier.forEach((id, position) => {
      const ring = Math.floor(position / perRing);
      const count = Math.min(perRing, frontier.length - ring * perRing);
      const radius = outer - ring * Math.min(52, outer * 0.42 / rings);
      const angle = Math.PI * (0.5 + 2 * (position % perRing) / count) + ring * 2.4;
      points.set(id, { x: Math.cos(angle) * radius, y: Math.sin(angle) * radius });
    });
  }
  return points;
}

export interface ComputedLayouts {
  radial: Point2D[];
  lr: Point2D[];
  tb: Point2D[];
  force: Point2D[];
  repo: Point2D[];
  group: Point2D[];
}

export function computeAllLayoutViews(payload: GraphApiPayload): ComputedLayouts {
  const n = payload.nodes.length;
  const tb = new Array<Point2D>(n);
  const lr = new Array<Point2D>(n);
  const force = new Array<Point2D>(n);

  for (const node of payload.nodes) {
    const h = node.layout.hierarchical;
    tb[node.id] = { x: h.x, y: h.y };
    // Apps (high y in TB) on the left, base libraries on the right for natural A -> B reading.
    lr[node.id] = { x: -h.y * 1.55, y: h.x * 0.64 };
    force[node.id] = { x: node.layout.force.x, y: node.layout.force.y };
  }

  const radial = computeRadialRings(payload.nodes);
  const repo = payload.nodes.map((node) => node.layout.repo);
  const group = payload.nodes.map((node) => node.layout.group);
  return { radial, lr, tb, force, repo, group };
}

function computeRadialRings(nodes: ApiNode[]): Point2D[] {
  const n = nodes.length;
  const coords = new Array<Point2D>(n);
  if (n === 0) {
    return coords;
  }
  if (n === 1) {
    coords[0] = { x: 0, y: 0 };
    return coords;
  }

  // Group nodes by level; level 0 (standalone) placed on the outermost halo ring.
  let maxLevel = 0;
  for (const node of nodes) {
    if (node.level > maxLevel) {
      maxLevel = node.level;
    }
  }

  const buckets = new Map<number, ApiNode[]>();
  for (const node of nodes) {
    const ringKey = node.level === 0 ? maxLevel + 1 : node.level;
    const list = buckets.get(ringKey);
    if (list) {
      list.push(node);
    } else {
      buckets.set(ringKey, [node]);
    }
  }

  const ringKeys = Array.from(buckets.keys()).sort((a, b) => a - b);
  let currentRadius = 90;

  for (const key of ringKeys) {
    const ringNodes = buckets.get(key) ?? [];
    // Sort by repo, then backend hierarchical x rank, then name for radial sector alignment.
    ringNodes.sort(
      (a, b) =>
        a.repo.localeCompare(b.repo) ||
        a.layout.hierarchical.x - b.layout.hierarchical.x ||
        a.name.localeCompare(b.name),
    );

    // Split dense rings into concentric sub-rings so nodes keep comfortable angular spacing.
    const minArcSpacing = 26;
    const maxPerSubRing = Math.max(12, Math.floor((2 * Math.PI * currentRadius) / minArcSpacing));
    const subRings = Math.max(1, Math.ceil(ringNodes.length / maxPerSubRing));
    const perSubRing = Math.ceil(ringNodes.length / subRings);
    const subRingStep = 34;

    for (let i = 0; i < ringNodes.length; i += 1) {
      const node = ringNodes[i]!;
      const subIdx = Math.floor(i / perSubRing);
      const posInSub = i % perSubRing;
      const subCount =
        subIdx === subRings - 1 ? ringNodes.length - subIdx * perSubRing : perSubRing;

      const r = currentRadius + subIdx * subRingStep;
      // Offset each sub-ring slightly to stagger nodes cleanly.
      const angleOffset = key * 2.4 + subIdx * 1.7;
      const angle = (posInSub / Math.max(1, subCount)) * 2 * Math.PI + angleOffset;

      coords[node.id] = {
        x: r * Math.cos(angle),
        y: r * Math.sin(angle),
      };
    }

    currentRadius += subRings * subRingStep + 46;
  }

  // Normalize to [-960, 960] preserving circular aspect ratio.
  let maxAbs = 1;
  for (let i = 0; i < n; i += 1) {
    const p = coords[i]!;
    maxAbs = Math.max(maxAbs, Math.abs(p.x), Math.abs(p.y));
  }
  const scale = 960 / maxAbs;
  for (let i = 0; i < n; i += 1) {
    const p = coords[i]!;
    coords[i] = { x: p.x * scale, y: p.y * scale };
  }

  return coords;
}
