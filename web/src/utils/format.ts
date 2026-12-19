import type { ApiNode, SizeMetricKey } from "../types";

export function formatBytes(bytes: number): string {
  const kib = 1024;
  const mib = kib * 1024;
  const gib = mib * 1024;

  if (bytes >= gib) {
    return `${(bytes / gib).toFixed(2)} GiB`;
  }
  if (bytes >= mib) {
    return `${(bytes / mib).toFixed(2)} MiB`;
  }
  if (bytes >= kib) {
    return `${(bytes / kib).toFixed(1)} KiB`;
  }
  return `${bytes} B`;
}

export function formatDate(unixSeconds: number | null): string {
  if (unixSeconds === null || !Number.isFinite(unixSeconds)) {
    return "Unknown";
  }
  const d = new Date(unixSeconds * 1000);
  if (Number.isNaN(d.getTime())) {
    return "Unknown";
  }
  return d.toISOString().slice(0, 10);
}

export function metricLabel(key: SizeMetricKey): string {
  switch (key) {
    case "exclusive_size":
      return "Exclusive";
    case "isize":
      return "Installed";
    case "cssize":
      return "Cascade Reclaim (-Rcs)";
    case "csize":
      return "Cascade (-Rc)";
    case "shared_apportioned_size":
      return "Shared Apportioned";
  }
}

export function searchPackages(nodes: ApiNode[], rawQuery: string, limit = 16): ApiNode[] {
  const query = rawQuery.trim().toLowerCase();
  if (!query) {
    return [];
  }

  const scored: Array<{ node: ApiNode; score: number }> = [];
  for (const node of nodes) {
    const nameLower = node.name.toLowerCase();
    let score = -1;
    if (nameLower === query) {
      score = 1000;
    } else if (nameLower.startsWith(query)) {
      score = 800 - nameLower.length;
    } else {
      const idx = nameLower.indexOf(query);
      if (idx >= 0) {
        score = 600 - idx * 3 - nameLower.length;
      } else if (isSubsequence(query, nameLower)) {
        score = 300 - nameLower.length;
      } else if (node.desc.toLowerCase().includes(query)) {
        score = 100;
      }
    }

    if (score >= 0) {
      scored.push({ node, score });
    }
  }

  scored.sort(
    (a, b) =>
      b.score - a.score ||
      b.node.metrics.exclusive_size - a.node.metrics.exclusive_size ||
      a.node.name.localeCompare(b.node.name),
  );

  return scored.slice(0, limit).map((item) => item.node);
}

function isSubsequence(needle: string, haystack: string): boolean {
  let ni = 0;
  for (let hi = 0; hi < haystack.length && ni < needle.length; hi += 1) {
    if (haystack.charCodeAt(hi) === needle.charCodeAt(ni)) {
      ni += 1;
    }
  }
  return ni === needle.length;
}
