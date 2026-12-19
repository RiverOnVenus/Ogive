import type { ApiNode, BlockedDep, GraphApiPayload, TraceResult, WhatIfResult } from "../types";

export interface GraphIndex {
  requirements: number[][][];
  idsByName: Map<string, number>;
  nodesById: ApiNode[];
  hardDeps: number[][];
  hardRevDeps: number[][];
  optDeps: number[][];
  optRevDeps: number[][];
  sccSizes: Map<number, number>;
  mandatoryRevDeps: number[][];
  multiRevDeps: number[][];
  multiRequirements: number[][][];
}

export function buildGraphIndex(payload: GraphApiPayload): GraphIndex {
  const n = payload.nodes.length;
  const nodesById: ApiNode[] = new Array<ApiNode>(n);
  const hardDeps: number[][] = Array.from({ length: n }, () => []);
  const hardRevDeps: number[][] = Array.from({ length: n }, () => []);
  const optDeps: number[][] = Array.from({ length: n }, () => []);
  const optRevDeps: number[][] = Array.from({ length: n }, () => []);
  const sccSizes = new Map<number, number>();

  for (const node of payload.nodes) {
    nodesById[node.id] = node;
    sccSizes.set(node.scc_id, (sccSizes.get(node.scc_id) ?? 0) + 1);
  }

  for (const edge of payload.edges) {
    if (edge.kind === "depends") {
      hardDeps[edge.source]?.push(edge.target);
      hardRevDeps[edge.target]?.push(edge.source);
    } else {
      optDeps[edge.source]?.push(edge.target);
      optRevDeps[edge.target]?.push(edge.source);
    }
  }

  for (let i = 0; i < n; i += 1) {
    hardDeps[i]?.sort((a, b) => a - b);
    hardRevDeps[i]?.sort((a, b) => a - b);
    optDeps[i]?.sort((a, b) => a - b);
    optRevDeps[i]?.sort((a, b) => a - b);
  }

  const mandatoryRevDeps: number[][] = Array.from({ length: n }, () => []);
  const multiRevDeps: number[][] = Array.from({ length: n }, () => []);
  const multiRequirements: number[][][] = Array.from({ length: n }, () => []);
  for (let parent = 0; parent < n; parent += 1) {
    const reqs = payload.requirements[parent];
    if (!reqs) continue;
    let hasMulti = false;
    for (const providers of reqs) {
      if (providers.length === 1) {
        const target = providers[0]!;
        const list = mandatoryRevDeps[target]!;
        if (list[list.length - 1] !== parent) list.push(parent);
      } else if (providers.length > 1) {
        hasMulti = true;
        multiRequirements[parent]!.push(providers);
      }
    }
    if (hasMulti) {
      for (const providers of multiRequirements[parent]!) {
        for (const target of providers) {
          const mand = mandatoryRevDeps[target]!;
          if (mand[mand.length - 1] === parent) continue;
          const multi = multiRevDeps[target]!;
          if (multi[multi.length - 1] !== parent) multi.push(parent);
        }
      }
    }
  }

  const idsByName = new Map(payload.nodes.map((node) => [node.name, node.id]));
  return {
    nodesById,
    idsByName,
    requirements: payload.requirements,
    hardDeps,
    hardRevDeps,
    optDeps,
    optRevDeps,
    sccSizes,
    mandatoryRevDeps,
    multiRevDeps,
    multiRequirements,
  };
}

export function isolatedCycles(index: GraphIndex): ApiNode[][] {
  const groups = new Map<number, ApiNode[]>();
  for (const node of index.nodesById) {
    if ((index.sccSizes.get(node.scc_id) ?? 0) < 2) continue;
    const group = groups.get(node.scc_id) ?? [];
    group.push(node);
    groups.set(node.scc_id, group);
  }
  return [...groups.values()].filter((group) => group.every((node) => {
    const internal = (source: number) => index.nodesById[source]?.scc_id === node.scc_id;
    return node.reason === "dependency" &&
      index.hardRevDeps[node.id]?.every(internal) && index.optRevDeps[node.id]?.every(internal);
  }));
}

function losesMultiRequirement(index: GraphIndex, parent: number, target: number, removed: Uint8Array): boolean {
  const reqs = index.multiRequirements[parent];
  if (!reqs || reqs.length === 0) return false;
  for (let i = 0; i < reqs.length; i += 1) {
    const group = reqs[i]!;
    let hasTarget = false;
    let allRemoved = true;
    for (let j = 0; j < group.length; j += 1) {
      const id = group[j]!;
      if (id === target) hasTarget = true;
      if (!removed[id]) {
        allRemoved = false;
        break;
      }
    }
    if (hasTarget && allRemoved) return true;
  }
  return false;
}

/**
 * TypeScript mirror of `src/graph/whatif.rs::simulate` for offline HTML export parity.
 */
export function simulateWhatIf(
  index: GraphIndex,
  rawTargets: number[],
  cascade: boolean,
  nosave: boolean,
): WhatIfResult {
  const n = index.nodesById.length;
  const targets = Array.from(new Set(rawTargets.filter((id) => id >= 0 && id < n))).sort(
    (a, b) => a - b,
  );

  const removed = new Uint8Array(n);
  const removedList: number[] = [];
  const cascadeRemoved: number[] = [];
  const blockedTargets: number[] = [];
  let commandTargets: number[] = [];

  if (cascade) {
    const isTarget = new Uint8Array(n);
    for (const t of targets) {
      isTarget[t] = 1;
      if (!removed[t]) {
        removed[t] = 1;
        removedList.push(t);
      }
    }
    let head = 0;
    while (head < removedList.length) {
      const u = removedList[head]!;
      head += 1;
      const mand = index.mandatoryRevDeps[u]!;
      for (let i = 0; i < mand.length; i += 1) {
        const rev = mand[i]!;
        if (!removed[rev]) {
          removed[rev] = 1;
          removedList.push(rev);
          if (!isTarget[rev]) cascadeRemoved.push(rev);
        }
      }
      const multi = index.multiRevDeps[u]!;
      for (let i = 0; i < multi.length; i += 1) {
        const rev = multi[i]!;
        if (!removed[rev] && losesMultiRequirement(index, rev, u, removed)) {
          removed[rev] = 1;
          removedList.push(rev);
          if (!isTarget[rev]) cascadeRemoved.push(rev);
        }
      }
    }
    cascadeRemoved.sort((a, b) => a - b);
    commandTargets = [...targets];
  } else {
    let active = [...targets];
    const activeFlags = new Uint8Array(n);
    for (const t of active) activeFlags[t] = 1;

    while (true) {
      const nextActive: number[] = [];
      let changed = false;
      for (const t of active) {
        let isBlocked = false;
        const mand = index.mandatoryRevDeps[t]!;
        for (let i = 0; i < mand.length; i += 1) {
          if (!activeFlags[mand[i]!]) {
            isBlocked = true;
            break;
          }
        }
        if (!isBlocked) {
          const multi = index.multiRevDeps[t]!;
          for (let i = 0; i < multi.length; i += 1) {
            const rev = multi[i]!;
            if (!activeFlags[rev] && losesMultiRequirement(index, rev, t, activeFlags)) {
              isBlocked = true;
              break;
            }
          }
        }
        if (isBlocked) {
          blockedTargets.push(t);
          changed = true;
        } else {
          nextActive.push(t);
        }
      }
      if (!changed) break;
      for (const t of active) activeFlags[t] = 0;
      for (const t of nextActive) activeFlags[t] = 1;
      active = nextActive;
    }
    blockedTargets.sort((a, b) => a - b);
    for (const t of active) {
      removed[t] = 1;
      removedList.push(t);
    }
    commandTargets = active;
  }

  // Kahn's O(1) remaining-reverse-degree expansion for reclaimed dependencies.
  const reclaimedDeps: number[] = [];
  const remDeg = new Int32Array(n).fill(-1);
  let head = 0;
  while (head < removedList.length) {
    const u = removedList[head]!;
    head += 1;
    const deps = index.hardDeps[u]!;
    for (let i = 0; i < deps.length; i += 1) {
      const dep = deps[i]!;
      if (removed[dep]) continue;
      const depNode = index.nodesById[dep];
      if (!depNode || depNode.reason !== "dependency") continue;
      let rem = remDeg[dep]!;
      if (rem === -1) rem = (index.hardRevDeps[dep]?.length ?? 0) - 1;
      else rem -= 1;
      remDeg[dep] = rem;
      if (rem === 0) {
        removed[dep] = 1;
        reclaimedDeps.push(dep);
        removedList.push(dep);
      }
    }
  }
  reclaimedDeps.sort((a, b) => a - b);

  const seenBlocked = new Uint8Array(n);
  const blockedDeps: BlockedDep[] = [];
  for (let i = 0; i < removedList.length; i += 1) {
    const u = removedList[i]!;
    const deps = index.hardDeps[u]!;
    for (let j = 0; j < deps.length; j += 1) {
      const dep = deps[j]!;
      if (removed[dep] || seenBlocked[dep]) continue;
      seenBlocked[dep] = 1;
      const blockedBy: number[] = [];
      const revs = index.hardRevDeps[dep]!;
      for (let k = 0; k < revs.length; k += 1) {
        const rev = revs[k]!;
        if (!removed[rev]) blockedBy.push(rev);
      }
      blockedDeps.push({ pkg: dep, blocked_by: blockedBy });
    }
  }
  blockedDeps.sort((a, b) => a.pkg - b.pkg);

  let totalReclaimBytes = 0;
  for (let i = 0; i < removedList.length; i += 1) {
    totalReclaimBytes += index.nodesById[removedList[i]!]?.metrics.isize ?? 0;
  }

  const suggestedCommand = formatSuggestedCommand(index, commandTargets, cascade, nosave);

  return {
    targets,
    cascade_removed: cascadeRemoved,
    reclaimed_deps: reclaimedDeps,
    blocked_deps: blockedDeps,
    blocked_targets: blockedTargets,
    total_reclaim_bytes: totalReclaimBytes,
    suggested_command: suggestedCommand,
  };
}

/**
 * TypeScript mirror of `src/graph/whatif.rs::trace_explicit_paths`.
 */
export function traceExplicitPaths(
  index: GraphIndex,
  target: number,
  includeOpt: boolean,
): TraceResult {
  const n = index.nodesById.length;
  const targetNode = index.nodesById[target];
  const isExplicit = targetNode?.reason === "explicit";

  const dist = new Int32Array(n).fill(-1);
  const nextTowardTarget = new Int32Array(n).fill(-1);
  const queue: number[] = [target];
  dist[target] = 0;

  let head = 0;
  while (head < queue.length) {
    const u = queue[head]!;
    head += 1;
    const nextDist = (dist[u] ?? 0) + 1;

    for (const parent of index.hardRevDeps[u] ?? []) {
      if (dist[parent] === -1) {
        dist[parent] = nextDist;
        nextTowardTarget[parent] = u;
        queue.push(parent);
      }
    }

    if (includeOpt) {
      for (const parent of index.optRevDeps[u] ?? []) {
        if (dist[parent] === -1) {
          dist[parent] = nextDist;
          nextTowardTarget[parent] = u;
          queue.push(parent);
        }
      }
    }
  }

  const paths: number[][] = [];
  for (let id = 0; id < n; id += 1) {
    const node = index.nodesById[id];
    if (!node || id === target || node.reason !== "explicit" || dist[id] === -1) {
      continue;
    }
    const path: number[] = [];
    let curr = id;
    while (curr !== -1) {
      path.push(curr);
      if (curr === target) {
        break;
      }
      curr = nextTowardTarget[curr] ?? -1;
    }
    paths.push(path);
  }

  paths.sort((a, b) => {
    if (a.length !== b.length) {
      return a.length - b.length;
    }
    for (let i = 0; i < a.length; i += 1) {
      const diff = (a[i] ?? 0) - (b[i] ?? 0);
      if (diff !== 0) {
        return diff;
      }
    }
    return 0;
  });

  return {
    target,
    is_explicit: isExplicit,
    paths,
  };
}

function formatSuggestedCommand(
  index: GraphIndex,
  commandTargets: number[],
  cascade: boolean,
  nosave: boolean,
): string {
  if (commandTargets.length === 0) {
    return "";
  }
  const flags = `-R${cascade ? "c" : ""}${nosave ? "n" : ""}s`;
  const safeRe = /^[A-Za-z0-9@._+-]+$/;
  const args = commandTargets.map((id) => {
    const name = index.nodesById[id]?.name ?? String(id);
    return safeRe.test(name) ? name : `'${name.replace(/'/g, "'\\''")}'`;
  });
  return `pacman ${flags} ${args.join(" ")}`;
}
