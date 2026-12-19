import { describe, expect, it, vi } from "vitest";
import providerCases from "../../../tests/fixtures/providers.json";
import { neighborhood } from "./layouts";
import { NodeMotion, drift, flowMarkers } from "./motion";
import type { VisualState } from "./sigmaController";
import { graphView, matchesFilters, virtualGroups } from "./view";
import type { ApiNode, GraphApiPayload, GraphEdge } from "../types";
import { buildGraphIndex, isolatedCycles, simulateWhatIf, traceExplicitPaths } from "./whatif";

function makeNode(
  id: number,
  name: string,
  size: number,
  reason: "explicit" | "dependency",
): ApiNode {
  return {
    id,
    name,
    version: "1.0-1",
    desc: `Package ${name}`,
    repo: "extra",
    reason,
    is_orphan: false,
    level: 1,
    scc_id: id,
    groups: [],
    provides: [],
    install_date: 1700000000,
    metrics: {
      isize: size,
      csize: size,
      cssize: size,
      exclusive_size: size,
      shared_apportioned_size: reason === "explicit" ? size : 0,
    },
    layout: {
      hierarchical: { x: 0, y: 0 },
      force: { x: 0, y: 0 },
      repo: { x: 0, y: 0 },
      group: { x: 0, y: 0 },
    },
  };
}

function makePayload(nodes: ApiNode[], edges: GraphEdge[]): GraphApiPayload {
  return {
    schema_version: 2,
    snapshot_id: "test",
    virtual_dependencies: [],
    requirements: nodes.map((node) => edges.filter((edge) =>
      edge.kind === "depends" && edge.source === node.id).map((edge) => [edge.target])),
    generated_at_unix: 1700000000,
    db_path: "/synthetic",
    warnings: [],
    summary: {
      total_packages: nodes.length,
      explicit_packages: nodes.filter((n) => n.reason === "explicit").length,
      dependency_packages: nodes.filter((n) => n.reason === "dependency").length,
      orphan_packages: 0,
      total_installed_bytes: nodes.reduce((s, n) => s + n.metrics.isize, 0),
      repos: [],
    },
    nodes,
    edges,
  };
}

it("keeps moving nodes on their radial ring or topology level", () => {
  const base = { x: 350, y: 610 };
  const point = { ...base };
  for (const time of [0, 1, 5, 19, 260]) {
    drift(point, base, "radial", time, 1, 0.5);
    expect(Math.hypot(point.x, point.y)).toBeCloseTo(Math.hypot(base.x, base.y), 9);
    drift(point, base, "lr", time, 1, 0.5);
    expect(point.x).toBe(base.x);
    drift(point, base, "tb", time, 1, 0.5);
    expect(point.y).toBe(base.y);
  }
});

it("rotates directional markers across every hub edge without showing more than 24 at once", () => {
  const edges: GraphEdge[] = Array.from({ length: 103 }, (_, index) => ({
    source: index + 1, target: 0, is_cycle: false, kind: "depends",
  }));
  const seen = new Set<number>();
  expect(flowMarkers([], 0)).toEqual([]);
  for (let time = 0; time < 15; time++) {
    const markers = flowMarkers(edges, time);
    expect(markers).toHaveLength(24);
    expect(new Set(markers.map(({ edge }) => edge)).size).toBe(24);
    for (const { edge, progress } of markers) {
      expect(progress).toBeGreaterThanOrEqual(0);
      expect(progress).toBeLessThan(1);
      seen.add(edge.source);
    }
  }
  expect(seen.size).toBe(edges.length);
});

it("pins only hovered and selected nodes and eases them back into motion on release", () => {
  const edges: GraphEdge[] = [
    { source: 3, target: 0, kind: "depends", is_cycle: false },
    { source: 0, target: 1, kind: "depends", is_cycle: false },
    { source: 1, target: 2, kind: "depends", is_cycle: false },
    { source: 0, target: 2, kind: "optdepends", is_cycle: false },
  ];
  const payload = makePayload([
    makeNode(0, "app", 100, "dependency"), makeNode(1, "lib", 70, "dependency"),
    makeNode(2, "base", 20, "dependency"), makeNode(3, "suite", 130, "explicit"),
  ], edges);
  payload.nodes[0]!.layout.repo = { x: 80, y: 140 };
  const index = buildGraphIndex(payload);
  const focus = (selected: number | null, hovered: number | null) => graphView(index, {
    filters: { minimum: 0, maximum: null, group: null, hubLimit: 100 }, hidden: new Set(),
    local: null, repo: null, cycles: false, optional: false, selected, hovered,
    explicitOnly: false, simulation: null,
    trace: selected === null ? null : { paths: [[3, 0]], target: selected, is_explicit: false },
  });
  const state: VisualState = {
    motion: true, portrait: false, neighborhood: null, theme: "light", layoutMode: "radial",
    sizeMetric: "isize", colorMode: "reason", edgesMode: "focus", showOptEdges: false,
    cyclesOnly: false, view: focus(null, null), ungrouped: "Other", selectedId: null, hoveredId: null,
    searchMatchIds: new Set(), whatIfActive: false,
  };
  let frame: FrameRequestCallback | undefined;
  vi.stubGlobal("requestAnimationFrame", (next: FrameRequestCallback) => { frame = next; return 1; });
  vi.stubGlobal("cancelAnimationFrame", () => { frame = undefined; });
  try {
    const render = vi.fn();
    const motion = new NodeMotion(payload, state, render);
    motion.update(state);
    const start = { ...motion.points[0] };
    frame?.(100);
    frame?.(200);
    expect(motion.points[0]).not.toEqual(start);
    const pinned = { ...motion.points[0]! };
    const neighbor = { ...motion.points[1] };
    motion.update({ ...state, hoveredId: 0, view: focus(null, 0) });
    frame?.(280);
    expect(motion.points[0]).toEqual(pinned);
    expect(motion.points[1]).not.toEqual(neighbor);
    const selected = { ...state, selectedId: 0, view: focus(0, null) };
    motion.update(selected);
    expect(motion.edges).toEqual([edges[2], edges[1], edges[0]]);
    const before = { ...motion.points[1] };
    for (let time = 360; time <= 2200; time += 80) frame?.(time);
    expect(motion.points[0]).toEqual(pinned);
    expect(motion.points[1]).not.toEqual(before);
    const hovered = { ...motion.points[1] };
    motion.update({ ...selected, hoveredId: 1 });
    frame?.(2300);
    expect(motion.points[0]).toEqual(pinned);
    expect(motion.points[1]).toEqual(hovered);
    motion.update(state);
    frame?.(2340);
    const released = motion.points[0]!;
    const displacement = Math.hypot(released.x - pinned.x, released.y - pinned.y);
    expect(displacement).toBeGreaterThan(0);
    expect(displacement).toBeLessThan(10);
    motion.update({ ...state, layoutMode: "force" });
    frame?.(performance.now() + 150);
    expect(render).toHaveBeenLastCalledWith("moving");
    motion.update({ ...state, layoutMode: "repo", portrait: true });
    motion.update({ ...state, layoutMode: "repo", portrait: true, motion: false });
    expect(render).toHaveBeenLastCalledWith("settled");
    expect(motion.points[0]).toEqual({ x: -140, y: -80 });
    expect(payload.nodes[0]!.layout.repo).toEqual({ x: 80, y: 140 });
    expect(frame).toBeUndefined();
    motion.update(state);
    motion.stop();
    expect(frame).toBeUndefined();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("separates isolated cycles from explicit and externally referenced cycles", () => {
  const members = [makeNode(0, "a", 10, "dependency"), makeNode(1, "b", 20, "dependency")];
  members[1]!.scc_id = 0;
  const nodes = [...members, makeNode(2, "app", 30, "explicit")];
  const edges: GraphEdge[] = [
    { source: 0, target: 1, kind: "depends", is_cycle: true },
    { source: 1, target: 0, kind: "depends", is_cycle: true },
  ];
  expect(isolatedCycles(buildGraphIndex(makePayload(nodes, edges)))).toEqual([members]);
  for (const kind of ["depends", "optdepends"] as const) {
    const external = { source: 2, target: 0, kind, is_cycle: false };
    expect(isolatedCycles(buildGraphIndex(makePayload(nodes, [...edges, external])))).toEqual([]);
  }
  members[0]!.reason = "explicit";
  expect(isolatedCycles(buildGraphIndex(makePayload(nodes, edges)))).toEqual([]);
});

describe("offline whatif and trace parity with Rust graph engine", () => {
  const nodes = [
    makeNode(0, "app-a", 1000, "explicit"),
    makeNode(1, "app-b", 2000, "explicit"),
    makeNode(2, "lib-a", 300, "dependency"),
    makeNode(3, "lib-shared", 400, "dependency"),
    makeNode(4, "opt-helper", 150, "dependency"),
  ];
  const edges: GraphEdge[] = [
    { source: 0, target: 2, kind: "depends", is_cycle: false },
    { source: 0, target: 3, kind: "depends", is_cycle: false },
    { source: 1, target: 3, kind: "depends", is_cycle: false },
    { source: 0, target: 4, kind: "optdepends", is_cycle: false },
  ];
  const index = buildGraphIndex(makePayload(nodes, edges));

  it("distinguishes two hops and suppresses indirect paths through hubs until selected", () => {
    const focus = (hubLimit: number, selected: number | null, hidden: number[]) => graphView(index, {
      filters: { minimum: 0, maximum: null, group: null, hubLimit }, hidden: new Set(hidden),
      local: null, repo: null, cycles: false, optional: false, selected, hovered: 3,
      explicitOnly: false, trace: null, simulation: null,
    });
    const full = focus(0, 0, []);
    expect([...full.direct]).toEqual([2, 3]);
    expect([...full.second]).toEqual([1]);
    expect(full.secondaryEdge(1, 3)).toBe(true);
    expect(focus(1, 0, []).second.size).toBe(0);
    expect(focus(1, null, []).suppress(1, 3)).toBe(true);
    expect(focus(1, 3, []).suppress(1, 3)).toBe(false);
    expect([...focus(1, 3, []).direct]).toEqual([0, 1]);
    expect(focus(0, 0, [3]).second.size).toBe(0);
    expect(simulateWhatIf(index, [0], false, false).blocked_deps).toEqual([{ pkg: 3, blocked_by: [1] }]);
  });

  it("matches secondary group membership and inclusive topology bounds", () => {
    const filters = { minimum: 1, maximum: 2, group: "tools", hubLimit: 100 };
    const node = { ...nodes[0]!, groups: ["desktop", "tools"] };
    expect(matchesFilters(node, filters)).toBe(true);
    expect(matchesFilters({ ...node, level: 2 }, filters)).toBe(true);
    expect(matchesFilters({ ...node, level: 3 }, filters)).toBe(false);
    expect(matchesFilters({ ...node, level: 0 }, filters)).toBe(false);
    expect(matchesFilters(nodes[0]!, { ...filters, group: "" })).toBe(true);
  });

  it("separates virtual versions, providers, hard and optional consumers", () => {
    const groups = virtualGroups([
      { source: 0, kind: "depends", requirement: "shell>=2", providers: [2, 3] },
      { source: 1, kind: "optdepends", requirement: "shell>=2", providers: [2, 3] },
      { source: 1, kind: "depends", requirement: "shell>=3", providers: [3] },
    ]);
    expect(groups).toHaveLength(2);
    expect(groups[0]?.consumers).toEqual(new Set([0]));
    expect(groups[0]?.optional).toEqual(new Set([1]));
    expect(groups[0]?.providers).toEqual(new Set([2, 3]));
    expect(groups[1]?.providers).toEqual(new Set([3]));
  });

  it("limits both dependency directions by distance and optional edges", () => {
    const direct = neighborhood(index, 0, 1, false, new Set());
    expect([...direct.keys()]).toEqual([0, 2, 3]);
    expect(direct.get(0)).toEqual({ x: 0, y: 0 });
    expect([...neighborhood(index, 0, 2, true, new Set()).keys()]).toEqual([0, 2, 3, 4, 1]);
    expect([...neighborhood(index, 4, 2, false, new Set()).keys()]).toEqual([4]);
    expect([...neighborhood(index, 0, 2, true, new Set([3])).keys()]).toEqual([0, 2, 4]);
  });

  it("includes only the extra bytes released by the next target", () => {
    const first = simulateWhatIf(index, [0], false, false);
    const both = simulateWhatIf(index, [...first.targets, 1], false, false);
    expect(both.total_reclaim_bytes - first.total_reclaim_bytes).toBe(2400);
  });

  it("matches single-target removal with shared blocker", () => {
    const res = simulateWhatIf(index, [0], false, false);
    expect(res.blocked_targets).toEqual([]);
    expect(res.reclaimed_deps).toEqual([2]);
    expect(res.blocked_deps).toEqual([{ pkg: 3, blocked_by: [1] }]);
    expect(res.total_reclaim_bytes).toBe(1300);
    expect(res.suggested_command).toBe("pacman -Rs app-a");
    expect(simulateWhatIf(index, [0], false, true).suggested_command).toBe("pacman -Rns app-a");
  });

  it("unlocks shared dependency when both holders are selected", () => {
    const res = simulateWhatIf(index, [0, 1], false, false);
    expect(res.blocked_targets).toEqual([]);
    expect(res.blocked_deps).toEqual([]);
    expect(res.reclaimed_deps).toEqual([2, 3]);
    expect(res.total_reclaim_bytes).toBe(3700);
    expect(res.suggested_command).toBe("pacman -Rs app-a app-b");
  });

  it("blocks removing required dependency when cascade is false and cascades when true", () => {
    const blocked = simulateWhatIf(index, [3], false, false);
    expect(blocked.blocked_targets).toEqual([3]);
    expect(blocked.total_reclaim_bytes).toBe(0);
    expect(blocked.suggested_command).toBe("");

    const cascaded = simulateWhatIf(index, [3], true, false);
    expect(cascaded.blocked_targets).toEqual([]);
    expect(cascaded.cascade_removed).toEqual([0, 1]);
    expect(cascaded.reclaimed_deps).toEqual([2]);
    expect(cascaded.total_reclaim_bytes).toBe(3700);
    expect(cascaded.suggested_command).toBe("pacman -Rcs lib-shared");
  });

  it("traces explicit paths with and without optional dependencies", () => {
    const hardOnly = traceExplicitPaths(index, 4, false);
    expect(hardOnly.paths).toEqual([]);

    const withOpt = traceExplicitPaths(index, 4, true);
    expect(withOpt.paths).toEqual([[0, 4]]);

    const sharedTrace = traceExplicitPaths(index, 3, false);
    expect(sharedTrace.paths).toEqual([
      [0, 3],
      [1, 3],
    ]);
  });

  it("terminates cleanly on cyclic dependency graphs", () => {
    const cycNodes = [
      makeNode(0, "app", 100, "explicit"),
      makeNode(1, "cyc-a", 200, "dependency"),
      makeNode(2, "cyc-b", 300, "dependency"),
    ];
    const cycEdges: GraphEdge[] = [
      { source: 0, target: 1, kind: "depends", is_cycle: false },
      { source: 1, target: 2, kind: "depends", is_cycle: true },
      { source: 2, target: 1, kind: "depends", is_cycle: true },
    ];
    const cycIdx = buildGraphIndex(makePayload(cycNodes, cycEdges));

    const trace = traceExplicitPaths(cycIdx, 2, false);
    expect(trace.paths).toEqual([[0, 1, 2]]);

    const cascade = simulateWhatIf(cycIdx, [2], true, false);
    expect(cascade.cascade_removed).toEqual([0, 1]);
    expect(cascade.total_reclaim_bytes).toBe(600);
  });
});

it.each(providerCases)("checks remaining providers for $version / $targets / $cascade", (scenario) => {
  const payload = makePayload([
    makeNode(0, "app", 10240, "explicit"),
    makeNode(1, "bash-lite", 2048, "dependency"),
    makeNode(2, "other", 1024, "explicit"),
  ], scenario.providers.map((target) => ({source: 0, target, kind: "depends", is_cycle: false})));
  payload.requirements[0] = [scenario.providers];
  const result = simulateWhatIf(buildGraphIndex(payload), scenario.targets, scenario.cascade, false);
  expect(result.total_reclaim_bytes).toBe(scenario.bytes);
});
