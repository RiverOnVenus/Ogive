export type Locale = "en" | "zh";

export interface Messages {
  graphTitle: string;
  fullGraph: string;
  oneHop: string;
  twoHops: string;
  secondHop: string;
  view: string;
  stale: string;
  missing: string;
  nosave: string;
  affected: string;
  incremental: string;
  newDeps: string;
  copyError: string;
  storage: string;
  add: string;
  alternatives: string;
  offlineSnapshot: string;
  pkgs: string;
  explicit: string;
  orphans: string;
  searchPlaceholder: string;
  noMatchingPackages: string;
  layoutLabel: string;
  nodeMotion: string;
  layoutRadial: string;
  layoutLr: string;
  layoutTb: string;
  layoutForce: string;
  layoutRepo: string;
  layoutGroup: string;
  ungrouped: string;
  groupFilter: string;
  levels: string;
  limit: string;
  limitHint: string;
  unlimited: string;
  hideNode: string;
  hidden: string;
  restore: string;
  resetFilters: string;
  virtual: string;
  providers: string;
  consumers: string;
  optional: string;
  noVirtual: string;
  sizeLabel: string;
  metricExclusive: string;
  metricInstalled: string;
  metricCssize: string;
  metricCsize: string;
  metricShared: string;
  colorLabel: string;
  colorRepo: string;
  colorReason: string;
  edgesLabel: string;
  edgesFocus: string;
  edgesAll: string;
  edgesOff: string;
  repoLabel: string;
  allRepos: string;
  filterExplicitOnly: string;
  filterOptEdges: string;
  filterCycles: string;
  filterHideIsolated: string;
  fitView: string;
  reload: string;
  reloading: string;
  explorer: string;
  whatIf: string;
  themeLight: string;
  themeDark: string;
  loadingGraph: string;
  loadFailed: string;
  retry: string;
  parserWarnings: string;
  webglFallbackNotice: string;
  close: string;
  level: string;
  installedDate: string;
  unknown: string;
  groupPrefix: string;
  simulateRemoval: string;
  removeFromWhatIf: string;
  diskMetrics: string;
  whyInstalled: string;
  optToggle: string;
  computingTrace: string;
  explicitNoHolders: string;
  noExplicitPath: string;
  morePaths: (count: number) => string;
  dependsOn: (count: number) => string;
  requiredBy: (count: number) => string;
  optionalDeps: (count: number) => string;
  provides: (count: number) => string;
  none: string;
  moreItems: (count: number) => string;
  tabRankings: string;
  tabOrphans: string;
  tabWhatIf: string;
  rankingsSubtitle: string;
  noOrphansFound: string;
  orphanRule: string;
  optionalOnly: string;
  optionalHint: string;
  isolatedCycles: string;
  cycleHint: string;
  optionalFor: (count: number) => string;
  whatIfTitle: string;
  whatIfSubtitle: string;
  cascadeToggle: string;
  clear: string;
  selectedTargets: (count: number) => string;
  whatIfEmptyHint: string;
  totalReclaimable: string;
  whatIfSummaryCounts: (targets: number, cascade: number, reclaimed: number) => string;
  suggestedCommand: string;
  copy: string;
  copied: string;
  blockedTargets: (count: number) => string;
  blockedTargetsHint: string;
  cascadeRemoved: (count: number) => string;
  reclaimedDeps: (count: number) => string;
  blockedDeps: (count: number) => string;
  keptBy: string;
  legendTarget: string;
  legendCascade: string;
  legendReclaimed: string;
  legendBlockedDep: string;
  legendBlockedTarget: string;
  legendExplicit: string;
  legendDependency: string;
  legendOrphan: string;
  shortcutHint: string;
  tooltipDepends: string;
  tooltipRequiredBy: string;
  tooltipHint: string;
  reasonExplicit: string;
  reasonDependency: string;
  orphanTag: string;
  cycleTag: (size: number) => string;
  zoomIn: string;
  zoomOut: string;
  resetZoom: string;
}

const EN: Messages = {
  graphTitle: "Dependency graph",
  fullGraph: "Overview",
  oneHop: "1 hop",
  twoHops: "2 hops",
  view: "View",
  stale: "The package list changed. Reload to review your selection.",
  missing: "Removed from selection because these packages are no longer installed",
  nosave: "Skip configuration backups (-n)",
  affected: "Explicit packages removed by cascade",
  incremental: "Additional space if selected",
  newDeps: "Newly reclaimable dependencies",
  copyError: "Copy failed. Select the command to copy it manually.",
  storage: "Installed size",
  add: "Add",
  alternatives: "Alternative providers",
  offlineSnapshot: "Offline Snapshot",
  pkgs: "packages",
  explicit: "explicit",
  orphans: "orphans",
  searchPlaceholder: "Search packages...",
  noMatchingPackages: "No matching packages",
  layoutLabel: "Layout",
  nodeMotion: "Node motion",
  layoutRadial: "Radial Rings",
  layoutLr: "Left → Right",
  layoutTb: "Top → Down",
  layoutForce: "Force Clusters",
  secondHop: "Second hop",
  layoutRepo: "Repository clusters",
  layoutGroup: "Package groups",
  ungrouped: "Ungrouped",
  groupFilter: "Group",
  levels: "Level range",
  limit: "Hub threshold",
  limitHint: "Hide background edges above this dependent count. Select a package to reveal its links.",
  unlimited: "No limit",
  hideNode: "Hide node",
  hidden: "Hidden nodes",
  restore: "Restore all",
  resetFilters: "Reset filters",
  virtual: "Virtual dependencies",
  providers: "Providers",
  consumers: "Required by",
  optional: "Optional for",
  noVirtual: "No matching virtual dependencies",
  sizeLabel: "Size",
  metricExclusive: "Exclusive (-Rs)",
  metricInstalled: "Installed",
  metricCssize: "Cascade Reclaim (-Rcs)",
  metricCsize: "Cascade (-Rc)",
  metricShared: "Shared Apportioned",
  colorLabel: "Color",
  colorRepo: "Repository",
  colorReason: "Install Reason",
  edgesLabel: "Edges",
  edgesFocus: "On Focus",
  edgesAll: "Show All",
  edgesOff: "Hidden",
  repoLabel: "Repo",
  allRepos: "All",
  filterExplicitOnly: "Explicit",
  filterOptEdges: "Opt",
  filterCycles: "Cycles",
  filterHideIsolated: "Connected",
  fitView: "Fit",
  reload: "Reload",
  reloading: "Reloading...",
  explorer: "Explorer",
  whatIf: "What-If",
  themeLight: "Light",
  themeDark: "Dark",
  loadingGraph: "Loading pacman dependency graph...",
  loadFailed: "Failed to load graph",
  retry: "Retry",
  parserWarnings: "parser warning(s)",
  webglFallbackNotice: "WebGL unavailable in this browser. Using Canvas 2D fallback renderer.",
  close: "Close",
  level: "Level",
  installedDate: "Installed",
  unknown: "Unknown",
  groupPrefix: "group",
  simulateRemoval: "Add to simulation",
  removeFromWhatIf: "Remove from What-If queue",
  diskMetrics: "Disk usage",
  whyInstalled: "Why installed",
  optToggle: "opt",
  computingTrace: "Computing trace paths...",
  explicitNoHolders: "Explicitly installed, no other explicit package depends on it.",
  noExplicitPath: "No path from any explicitly installed package.",
  morePaths: (n) => `+${n} more explicit paths`,
  dependsOn: (n) => `Depends On (${n})`,
  requiredBy: (n) => `Required By (${n})`,
  optionalDeps: (n) => `Optional Dependencies (${n})`,
  provides: (n) => `Provides (${n})`,
  none: "None",
  moreItems: (n) => `+${n} more`,
  tabRankings: "Ranking",
  tabOrphans: "Orphans",
  tabWhatIf: "What-If",
  rankingsSubtitle: "Click a package to focus and inspect its dependencies",
  noOrphansFound: "No orphan dependency packages found.",
  orphanRule: "Installed as dependencies and neither required nor optional for another installed package.",
  optionalOnly: "Optional dependencies only",
  optionalHint: "Excluded from orphans. Select a package to see which installed packages list it as optional.",
  isolatedCycles: "Isolated dependency cycles",
  cycleHint: "All members were installed as dependencies. Only packages inside the group require them or list them as optional. Review each group separately.",
  optionalFor: (count) => `Optional for (${count})`,
  whatIfTitle: "What-If Removal Simulator",
  whatIfSubtitle: "Read-only in-memory simulation",
  cascadeToggle: "Cascade reverse dependents (-Rcs)",
  clear: "Clear",
  selectedTargets: (n) => `Selected Targets (${n})`,
  whatIfEmptyHint:
    "Choose + in the ranking or Shift-click a node to preview removal.",
  totalReclaimable: "Total Reclaimable Space",
  whatIfSummaryCounts: (targets, cascade, reclaimed) =>
    `${targets} selected · ${cascade} cascaded · ${reclaimed} reclaimed`,
  suggestedCommand: "Suggested Command",
  copy: "Copy",
  copied: "Copied",
  blockedTargets: (n) => `Blocked Targets (${n})`,
  blockedTargetsHint:
    "Required by other installed packages. Enable cascade (-Rcs) or select their holders.",
  cascadeRemoved: (n) => `Cascade Removed (${n})`,
  reclaimedDeps: (n) => `Reclaimed Dependencies (${n})`,
  blockedDeps: (n) => `Shared / Blocked Dependencies (${n})`,
  keptBy: "Kept by",
  legendTarget: "Target",
  legendCascade: "Cascade removed",
  legendReclaimed: "Reclaimed dep",
  legendBlockedDep: "Blocked dep",
  legendBlockedTarget: "Blocked target",
  legendExplicit: "Explicit",
  legendDependency: "Dependency",
  legendOrphan: "Orphan",
  shortcutHint: "Click to inspect · Double-click for 1 hop · Shift+click to simulate",
  tooltipDepends: "Deps",
  tooltipRequiredBy: "Req by",
  tooltipHint: "Click to inspect · Shift+Click What-If",
  reasonExplicit: "explicit",
  reasonDependency: "dependency",
  orphanTag: "orphan",
  cycleTag: (n) => `cycle(${n})`,
  zoomIn: "Zoom in",
  zoomOut: "Zoom out",
  resetZoom: "Fit graph",
};

const ZH: Messages = {
  graphTitle: "依赖关系图",
  fullGraph: "全图",
  oneHop: "一层",
  twoHops: "两层",
  view: "视图",
  stale: "软件包列表已更新，请刷新后核对所选软件包。",
  missing: "以下软件包已卸载，已从预演中移除",
  nosave: "跳过配置文件备份 (-n)",
  affected: "级联移除的显式安装包",
  incremental: "加入后额外回收",
  newDeps: "新增可回收依赖",
  copyError: "复制失败，请选中命令手动复制。",
  storage: "安装总量",
  add: "加入",
  alternatives: "可替代的提供者",
  offlineSnapshot: "离线快照",
  pkgs: "个包",
  explicit: "显式",
  orphans: "孤儿",
  searchPlaceholder: "搜索软件包...",
  noMatchingPackages: "未找到匹配的软件包",
  layoutLabel: "布局",
  nodeMotion: "节点动效",
  layoutRadial: "放射环形",
  layoutLr: "从左到右",
  layoutTb: "从上到下",
  layoutForce: "力导向簇",
  secondHop: "第二层关联",
  layoutRepo: "按仓库分区",
  layoutGroup: "按软件包组分区",
  ungrouped: "未分组",
  groupFilter: "软件包组",
  levels: "拓扑层级",
  limit: "公共库阈值",
  limitHint: "当反向依赖数超过阈值时隐藏背景连线。选中软件包可展开其直接连线。",
  unlimited: "不限",
  hideNode: "隐藏节点",
  hidden: "已隐藏节点",
  restore: "全部恢复",
  resetFilters: "重置筛选",
  virtual: "虚拟依赖",
  providers: "提供者",
  consumers: "必需依赖方",
  optional: "可选依赖方",
  noVirtual: "未找到匹配的虚拟依赖",
  sizeLabel: "体积",
  metricExclusive: "独占体积 (-Rs)",
  metricInstalled: "自身安装 (isize)",
  metricCssize: "级联回收 (-Rcs)",
  metricCsize: "级联影响 (-Rc)",
  metricShared: "共享分摊体积",
  colorLabel: "着色",
  colorRepo: "按仓库",
  colorReason: "按安装原因",
  edgesLabel: "连线",
  edgesFocus: "仅聚焦显示",
  edgesAll: "显示全部",
  edgesOff: "隐藏连线",
  repoLabel: "仓库",
  allRepos: "全部",
  filterExplicitOnly: "仅显式",
  filterOptEdges: "可选边",
  filterCycles: "仅环路",
  filterHideIsolated: "隐藏孤立",
  fitView: "适配视野",
  reload: "刷新",
  reloading: "刷新中...",
  explorer: "软件包",
  whatIf: "卸载模拟",
  themeLight: "亮色",
  themeDark: "暗色",
  loadingGraph: "正在加载 pacman 依赖图...",
  loadFailed: "加载依赖图失败",
  retry: "重试",
  parserWarnings: "条解析告警",
  webglFallbackNotice: "当前浏览器 WebGL 不可用，已自动切换至 Canvas 2D 渲染。",
  close: "关闭",
  level: "层级",
  installedDate: "安装日期",
  unknown: "未知",
  groupPrefix: "包组",
  simulateRemoval: "加入卸载模拟",
  removeFromWhatIf: "移出卸载模拟队列",
  diskMetrics: "磁盘归因指标",
  whyInstalled: "安装溯源（显式包路径）",
  optToggle: "含可选",
  computingTrace: "正在计算溯源路径...",
  explicitNoHolders: "此包为显式安装，且无其他显式包依赖它。",
  noExplicitPath: "没有任何显式安装包指向此包。",
  morePaths: (n) => `另有 ${n} 条显式包路径`,
  dependsOn: (n) => `直接依赖 (${n})`,
  requiredBy: (n) => `依赖此包 (${n})`,
  optionalDeps: (n) => `可选依赖 (${n})`,
  provides: (n) => `虚拟提供 (${n})`,
  none: "无",
  moreItems: (n) => `其余 ${n} 项`,
  tabRankings: "体积排行",
  tabOrphans: "孤儿包",
  tabWhatIf: "卸载模拟",
  rankingsSubtitle: "点击任意软件包立即定位并高亮其依赖关系",
  noOrphansFound: "未发现孤儿包。",
  orphanRule: "作为依赖安装，且没有其他已安装包将其列为必需或可选依赖。对应",
  optionalOnly: "仅被用作可选依赖",
  optionalHint: "这些包不计入孤儿包。点击包名可查看哪些软件包将它列为可选依赖。",
  isolatedCycles: "独立循环依赖",
  cycleHint: "组内软件包均作为依赖安装，彼此循环引用，组外没有必需或可选引用。请按组核查用途。",
  optionalFor: (count) => `将此包列为可选依赖的软件包 (${count})`,
  whatIfTitle: "卸载模拟 (What-If)",
  whatIfSubtitle: "纯内存只读模拟，不改动系统",
  cascadeToggle: "级联卸载反向依赖 (-Rcs)",
  clear: "清空",
  selectedTargets: (n) => `已选目标 (${n})`,
  whatIfEmptyHint: "点击左侧榜单或按住 Shift 点击画布节点，即可预览可回收空间与阻断依赖。",
  totalReclaimable: "预计可回收空间",
  whatIfSummaryCounts: (t, c, r) => `${t} 目标 · ${c} 级联 · ${r} 可回收依赖`,
  suggestedCommand: "建议执行命令",
  copy: "复制",
  copied: "已复制",
  blockedTargets: (n) => `被阻断的目标 (${n})`,
  blockedTargetsHint: "仍被其他已安装包依赖，请勾选级联卸载 (-Rcs) 或同时选中其上游包。",
  cascadeRemoved: (n) => `级联移除 (${n})`,
  reclaimedDeps: (n) => `连带可回收依赖 (${n})`,
  blockedDeps: (n) => `共享/被阻断依赖 (${n})`,
  keptBy: "仍被依赖",
  legendTarget: "目标包",
  legendCascade: "级联移除",
  legendReclaimed: "可回收依赖",
  legendBlockedDep: "被阻断依赖",
  legendBlockedTarget: "被阻断目标",
  legendExplicit: "显式安装",
  legendDependency: "依赖安装",
  legendOrphan: "孤儿包",
  shortcutHint: "单击查看详情 · 双击查看一层依赖 · Shift+点击模拟卸载",
  tooltipDepends: "依赖",
  tooltipRequiredBy: "被依赖",
  tooltipHint: "点击查看详情 · Shift+点击模拟卸载",
  reasonExplicit: "显式",
  reasonDependency: "依赖",
  orphanTag: "孤儿",
  cycleTag: (n) => `环路(${n})`,
  zoomIn: "放大",
  zoomOut: "缩小",
  resetZoom: "重置视图",
};

export function getMessages(locale: Locale): Messages {
  return locale === "zh" ? ZH : EN;
}
