import type { ApiNode, ColorMode, SimRole, ThemeMode } from "../types";

const KNOWN_REPO_COLORS_LIGHT: Record<string, string> = {
  core: "#0284c7",
  extra: "#4f46e5",
  multilib: "#9333ea",
  cachyos: "#0891b2",
  "cachyos-znver4": "#0e7490",
  "cachyos-v3": "#0d9488",
  "cachyos-v4": "#0f766e",
  archlinuxcn: "#d97706",
  local: "#e11d48",
  unknown: "#64748b",
};

const KNOWN_REPO_COLORS_DARK: Record<string, string> = {
  core: "#38bdf8",
  extra: "#6366f1",
  multilib: "#a855f7",
  cachyos: "#22d3ee",
  "cachyos-znver4": "#06b6d4",
  "cachyos-v3": "#14b8a6",
  "cachyos-v4": "#0891b2",
  archlinuxcn: "#f59e0b",
  local: "#fb7185",
  unknown: "#94a3b8",
};

const FALLBACK_LIGHT = [
  "#059669",
  "#db2777",
  "#7c3aed",
  "#ca8a04",
  "#2563eb",
  "#16a34a",
  "#ea580c",
  "#0d9488",
];

const FALLBACK_DARK = [
  "#34d399",
  "#f472b6",
  "#c084fc",
  "#fbbf24",
  "#60a5fa",
  "#4ade80",
  "#fb923c",
  "#2dd4bf",
];

export const SIM_ROLE_COLORS: Record<SimRole, string> = {
  target: "#dc2626",
  cascade_removed: "#ea580c",
  reclaimed_dep: "#059669",
  blocked_dep: "#ca8a04",
  blocked_target: "#db2777",
};

export interface ThemePalette {
  canvasBg: string;
  labelColor: string;
  dimmedNode: string;
  secondHop: string;
  edgeDefault: string;
  edgeDense: string;
  edgeOptional: string;
  edgeCycle: string;
  edgeDep: string;
  edgeRev: string;
  edgeTrace: string;
  edgeSimRemove: string;
  edgeSimReclaim: string;
  edgeSimBlocker: string;
  reasonExplicit: string;
  reasonDependency: string;
  reasonOrphan: string;
}

export function getThemePalette(theme: ThemeMode): ThemePalette {
  if (theme === "light") {
    return {
      canvasBg: "#f6f8f8",
      labelColor: "#243339",
      dimmedNode: "#dbe2e3",
      secondHop: "#a4bdbb",
      edgeDefault: "#cbd5e1",
      edgeDense: "#e9eef0",
      edgeOptional: "#e2e8f0",
      edgeCycle: "#e11d48",
      edgeDep: "#108875",
      edgeRev: "#666cb5",
      edgeTrace: "#059669",
      edgeSimRemove: "#ea580c",
      edgeSimReclaim: "#059669",
      edgeSimBlocker: "#ca8a04",
      reasonExplicit: "#118778",
      reasonDependency: "#92a5b5",
      reasonOrphan: "#cd7b34",
    };
  }
  return {
    canvasBg: "#101619",
    labelColor: "#e2e8f0",
    dimmedNode: "#1e293b",
    secondHop: "#455e63",
    edgeDefault: "#1e2d44",
    edgeDense: "#192228",
    edgeOptional: "#172336",
    edgeCycle: "#f43f5e",
    edgeDep: "#38bdf8",
    edgeRev: "#a855f7",
    edgeTrace: "#22c55e",
    edgeSimRemove: "#f97316",
    edgeSimReclaim: "#10b981",
    edgeSimBlocker: "#eab308",
    reasonExplicit: "#61cfb7",
    reasonDependency: "#64748b",
    reasonOrphan: "#f59e0b",
  };
}

export function getRepoColor(repo: string, theme: ThemeMode): string {
  const table = theme === "light" ? KNOWN_REPO_COLORS_LIGHT : KNOWN_REPO_COLORS_DARK;
  const known = table[repo];
  if (known !== undefined) {
    return known;
  }
  let hash = 0;
  for (let i = 0; i < repo.length; i += 1) {
    hash = (hash * 31 + repo.charCodeAt(i)) >>> 0;
  }
  const fallback = theme === "light" ? FALLBACK_LIGHT : FALLBACK_DARK;
  return fallback[hash % fallback.length] ?? "#64748b";
}

export function getNodeBaseColor(
  node: ApiNode,
  colorMode: ColorMode,
  theme: ThemeMode,
): string {
  if (colorMode === "repo") {
    return getRepoColor(node.repo, theme);
  }
  const palette = getThemePalette(theme);
  if (node.is_orphan) {
    return palette.reasonOrphan;
  }
  return node.reason === "explicit" ? palette.reasonExplicit : palette.reasonDependency;
}
