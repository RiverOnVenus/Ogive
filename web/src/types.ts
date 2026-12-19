export type InstallReason = "explicit" | "dependency";
export type EdgeKind = "depends" | "optdepends";
export type LayoutMode = "radial" | "lr" | "tb" | "force" | "repo" | "group";
export type EdgeDisplayMode = "focus" | "all" | "off";
export type ThemeMode = "light" | "dark";
export type SizeMetricKey =
  | "exclusive_size"
  | "isize"
  | "cssize"
  | "csize"
  | "shared_apportioned_size";
export type ColorMode = "repo" | "reason";

export type SimRole =
  | "target"
  | "cascade_removed"
  | "reclaimed_dep"
  | "blocked_dep"
  | "blocked_target";

export interface Point2D {
  x: number;
  y: number;
}

export interface NodeLayout {
  hierarchical: Point2D;
  force: Point2D;
  repo: Point2D;
  group: Point2D;
}

export interface PackageMetrics {
  isize: number;
  csize: number;
  cssize: number;
  exclusive_size: number;
  shared_apportioned_size: number;
}

export interface RepoSummary {
  name: string;
  count: number;
  installed_bytes: number;
}

export interface GraphSummary {
  total_packages: number;
  explicit_packages: number;
  dependency_packages: number;
  orphan_packages: number;
  total_installed_bytes: number;
  repos: RepoSummary[];
}

export interface ApiNode {
  id: number;
  name: string;
  version: string;
  desc: string;
  repo: string;
  reason: InstallReason;
  is_orphan: boolean;
  level: number;
  scc_id: number;
  groups: string[];
  provides: string[];
  install_date: number | null;
  metrics: PackageMetrics;
  layout: NodeLayout;
}

export interface GraphEdge {
  source: number;
  target: number;
  kind: EdgeKind;
  is_cycle: boolean;
}

export interface VirtualDependency {
  source: number;
  requirement: string;
  providers: number[];
  kind: EdgeKind;
}

export interface GraphApiPayload {
  schema_version: number;
  snapshot_id: string;
  requirements: number[][][];
  virtual_dependencies: VirtualDependency[];
  generated_at_unix: number;
  db_path: string;
  warnings: string[];
  summary: GraphSummary;
  nodes: ApiNode[];
  edges: GraphEdge[];
}

export interface BlockedDep {
  pkg: number;
  blocked_by: number[];
}

export interface WhatIfResult {
  targets: number[];
  cascade_removed: number[];
  reclaimed_deps: number[];
  blocked_deps: BlockedDep[];
  blocked_targets: number[];
  total_reclaim_bytes: number;
  suggested_command: string;
}

export interface TraceResult {
  target: number;
  is_explicit: boolean;
  paths: number[][];
}

export interface ReloadResponse {
  reloaded: boolean;
  build_ms: number;
  summary: GraphSummary;
}

declare global {
  interface Window {
    __OGIVE_DATA__?: GraphApiPayload;
  }
}
