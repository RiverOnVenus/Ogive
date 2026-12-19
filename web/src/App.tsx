import { useCallback, useEffect, useMemo, useRef, useState } from "preact/hooks";
import { ExplorerDrawer, type ExplorerTab } from "./components/ExplorerDrawer";
import { HoverTooltip } from "./components/HoverTooltip";
import { LegendBar } from "./components/LegendBar";
import { PackageDrawer } from "./components/PackageDrawer";
import { TopBar } from "./components/TopBar";
import { VirtualGraph } from "./components/VirtualGraph";
import { type GraphFilters, computeBaseVisibility, graphView, indexVirtualGroupsByNode, matchesFilters, virtualGroups } from "./graph/view";
import { Canvas2DController } from "./graph/canvasFallback";
import {
  type GraphViewController,
  type HoverEvent,
  SigmaController,
  type VisualState,
} from "./graph/sigmaController";
import { buildGraphIndex } from "./graph/whatif";
import { neighborhood } from "./graph/layouts";
import { StaleSnapshot, useSimulationRequest, useSnapshotQuery, useTraceRequest } from "./graph/queries";
import { type Locale, getMessages } from "./i18n";
import type {
  ColorMode,
  EdgeDisplayMode,
  GraphApiPayload,
  LayoutMode,
  SizeMetricKey,
  ThemeMode,
} from "./types";
import { searchPackages } from "./utils/format";

function readStoredPreference<T extends string>(key: string, allowed: readonly T[], fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    if (raw && (allowed as readonly string[]).includes(raw)) {
      return raw as T;
    }
  } catch {
    // Ignore storage errors in sandboxed/private contexts.
  }
  return fallback;
}

const initialFilters: GraphFilters = { group: null, minimum: 0, maximum: null, hubLimit: 100 };

function useMediaQuery(condition: string) {
  const query = useMemo(() => matchMedia(condition), [condition]);
  const [matches, setMatches] = useState(query.matches);
  useEffect(() => {
    const update = () => setMatches(query.matches);
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }, [query]);
  return matches;
}

export function App() {
  const offlineData = typeof window !== "undefined" ? window.__OGIVE_DATA__ : undefined;
  const offlineMode = offlineData !== undefined;

  // Defaults: Light theme + English locale.
  const [theme, setTheme] = useState<ThemeMode>(() =>
    readStoredPreference("ogive.theme", ["light", "dark"] as const, "light"),
  );
  const [locale, setLocale] = useState<Locale>(() =>
    readStoredPreference("ogive.locale", ["en", "zh"] as const, "en"),
  );
  const t = useMemo(() => getMessages(locale), [locale]);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    try {
      window.localStorage.setItem("ogive.theme", theme);
    } catch {
      // Ignore storage errors.
    }
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = locale;
    try {
      window.localStorage.setItem("ogive.locale", locale);
    } catch {
      // Ignore storage errors.
    }
  }, [locale]);

  const [payload, setPayload] = useState<GraphApiPayload | null>(offlineData ?? null);
  const [loading, setLoading] = useState<boolean>(!offlineMode);
  const [reloading, setReloading] = useState<boolean>(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [fallbackActive, setFallbackActive] = useState<boolean>(false);

  const [layoutMode, setLayoutMode] = useState<LayoutMode>("radial");
  const [motion, setMotion] = useState(() => readStoredPreference(
    "ogive.motion", ["on", "off"] as const, "on",
  ) === "on");
  const reduced = useMediaQuery("(prefers-reduced-motion: reduce)");
  const portrait = useMediaQuery("(max-width: 760px) and (orientation: portrait)");
  useEffect(() => {
    try {
      window.localStorage.setItem("ogive.motion", motion ? "on" : "off");
    } catch {
      return;
    }
  }, [motion]);
  const [sizeMetric, setSizeMetric] = useState<SizeMetricKey>("exclusive_size");
  const [colorMode, setColorMode] = useState<ColorMode>("reason");
  const [edgesMode, setEdgesMode] = useState<EdgeDisplayMode>("focus");
  const [explicitOnly, setExplicitOnly] = useState<boolean>(false);
  const [showOptEdges, setShowOptEdges] = useState<boolean>(false);
  const [cyclesOnly, setCyclesOnly] = useState<boolean>(false);
  const [repoFilter, setRepoFilter] = useState<string | null>(null);
  const [options, setOptions] = useState(initialFilters);
  const [hiddenNames, setHiddenNames] = useState<string[]>([]);
  const [virtual, setVirtual] = useState<string | null>(null);

  const [searchQuery, setSearchQuery] = useState<string>("");
  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [depth, setDepth] = useState<0 | 1 | 2>(0);
  const [hoverEv, setHoverEv] = useState<HoverEvent>({ id: null, x: 0, y: 0 });
  const [traceIncludeOpt, setTraceIncludeOpt] = useState<boolean>(false);

  const [explorerOpen, setExplorerOpen] = useState(() => window.innerWidth > 760);
  const [explorerTab, setExplorerTab] = useState<ExplorerTab>("rankings");
  const [targetNames, setTargetNames] = useState<string[]>([]);
  const [missingNames, setMissingNames] = useState<string[]>([]);
  const [whatIfCascade, setWhatIfCascade] = useState<boolean>(false);
  const [nosave, setNosave] = useState(false);
  useEffect(() => {
    if (targetNames.length === 0) {
      setNosave(false);
      setWhatIfCascade(false);
    }
  }, [targetNames]);

  const canvasRef = useRef<HTMLDivElement>(null);
  const controllerRef = useRef<GraphViewController | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);

  const graphIndex = useMemo(
    () => (payload ? buildGraphIndex(payload) : null),
    [payload],
  );
  useEffect(() => {
    if (!graphIndex) return;
    const missing = targetNames.filter((name) => !graphIndex.idsByName.has(name));
    if (missing.length) {
      setMissingNames(missing);
      setTargetNames(targetNames.filter((name) => graphIndex.idsByName.has(name)));
    }
    if (selectedName && !graphIndex.idsByName.has(selectedName)) {
      setSelectedName(null);
      setDepth(0);
    }
  }, [graphIndex, targetNames, selectedName]);
  const selectedId = selectedName ? graphIndex?.idsByName.get(selectedName) ?? null : null;
  const groups = useMemo(() => [...new Set(payload?.nodes.flatMap((node) => node.groups))].sort(), [payload]);
  const levels = useMemo(() => [...new Set([0, ...(payload?.nodes.map((node) => node.level) ?? [])])]
    .sort((left, right) => left - right), [payload]);
  const rankedNodes = useMemo(() => payload?.nodes.filter((node) =>
    matchesFilters(node, options) && (!cyclesOnly || (graphIndex?.sccSizes.get(node.scc_id) ?? 0) > 1)),
    [payload, graphIndex, options, cyclesOnly]);
  const virtualNodes = useMemo(() => virtualGroups(payload?.virtual_dependencies ?? []), [payload]);
  const virtualByNode = useMemo(() => indexVirtualGroupsByNode(virtualNodes), [virtualNodes]);
  const hidden = useMemo(() => new Set(hiddenNames.flatMap((name) =>
    graphIndex?.idsByName.get(name) ?? [])), [hiddenNames, graphIndex]);
  const whatIfTargets = useMemo(() => targetNames.flatMap((name) =>
    graphIndex?.idsByName.get(name) ?? []), [graphIndex, targetNames]);
  const localPoints = useMemo(() =>
    graphIndex && selectedId !== null && depth ? neighborhood(graphIndex, selectedId, depth, showOptEdges, hidden) : null,
    [graphIndex, selectedId, depth, showOptEdges, hidden]);
  const reportError = useCallback((error: unknown) => {
    setErrorMsg(error instanceof StaleSnapshot ? t.stale : String(error));
  }, [t]);
  const traceRequest = useTraceRequest(payload, graphIndex, offlineMode, selectedId, traceIncludeOpt);
  const simulation = useSimulationRequest(payload, graphIndex, offlineMode, whatIfTargets, whatIfCascade, nosave);
  const traceResult = useSnapshotQuery(traceRequest, reportError);
  const preview = useSnapshotQuery(simulation, reportError);
  const whatIfResult = errorMsg || loading || reloading ? null : preview;
  const closeDetails = useCallback(() => {
    setSelectedName(null);
    setDepth(0);
  }, []);
  const resetFilters = () => {
    setOptions(initialFilters);
    setRepoFilter(null);
    setCyclesOnly(false);
    setExplicitOnly(false);
    setShowOptEdges(false);
    setHiddenNames([]);
    setDepth(0);
  };
  const restore = (name: string | null) => {
    setHiddenNames((names) => name === null ? [] : names.filter((item) => item !== name));
  };

  const loadGraphFromServer = useCallback(async () => {
    setLoading(true);
    setErrorMsg(null);
    try {
      const resp = await fetch("/api/graph");
      if (!resp.ok) {
        const text = await resp.text();
        throw new Error(`HTTP ${resp.status}: ${text}`);
      }
      const data = (await resp.json()) as GraphApiPayload;
      if (data.schema_version !== 2) throw new Error("Unsupported graph version");
      setMissingNames([]);
      setRepoFilter((repo) => data.summary.repos.some((item) => item.name === repo) ? repo : null);
      const installed = new Set(data.nodes.map((node) => node.name));
      setHiddenNames((names) => names.filter((name) => installed.has(name)));
      setOptions((current) => ({
        ...current,
        group: current.group && !data.nodes.some((node) => node.groups.includes(current.group ?? "")) ? null : current.group,
        minimum: data.nodes.some((node) => node.level === current.minimum) ? current.minimum : 0,
        maximum: data.nodes.some((node) => node.level === current.maximum) ? current.maximum : null,
      }));
      setHoverEv({ id: null, x: 0, y: 0 });
      setPayload(data);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Failed to load graph data");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (!offlineMode) {
      void loadGraphFromServer();
    }
  }, [offlineMode, loadGraphFromServer]);

  const handleReload = useCallback(async () => {
    if (offlineMode) return;
    setReloading(true);
    setErrorMsg(null);
    try {
      const resp = await fetch("/api/reload", { method: "POST" });
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status}`);
      }
      await loadGraphFromServer();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Reload failed");
    } finally {
      setReloading(false);
    }
  }, [offlineMode, loadGraphFromServer]);

  const searchResults = useMemo(() => {
    if (!payload || !searchQuery.trim()) return [];
    return searchPackages(payload.nodes, searchQuery, 16);
  }, [payload, searchQuery]);

  const searchMatchIds = useMemo(
    () => new Set(searchResults.map((n) => n.id)),
    [searchResults],
  );

  const baseVisibility = useMemo(() => graphIndex && computeBaseVisibility(graphIndex, {
    filters: options, hidden, local: localPoints, repo: repoFilter, cycles: cyclesOnly, optional: showOptEdges,
  }), [graphIndex, options, hidden, localPoints, repoFilter, cyclesOnly, showOptEdges]);

  const whatIfActive =
    explorerOpen && explorerTab === "whatif" && whatIfTargets.length > 0;
  const view = useMemo(() => graphIndex && baseVisibility && graphView(graphIndex, {
    filters: options, hidden, local: localPoints, repo: repoFilter, cycles: cyclesOnly,
    optional: showOptEdges, selected: selectedId, hovered: hoverEv.id,
    explicitOnly, trace: traceResult, simulation: whatIfActive ? whatIfResult : null,
    base: baseVisibility,
  }), [graphIndex, baseVisibility, options, hidden, localPoints, repoFilter, cyclesOnly, showOptEdges, selectedId,
    hoverEv.id, explicitOnly, traceResult, whatIfActive, whatIfResult]);

  const handleToggleWhatIfTarget = useCallback((id: number) => {
    const name = graphIndex?.nodesById[id]?.name;
    if (!name) return;
    if (window.innerWidth <= 1100) closeDetails();
    setExplorerOpen(true);
    setExplorerTab("whatif");
    setTargetNames((prev) =>
      prev.includes(name) ? prev.filter((item) => item !== name) : [...prev, name],
    );
  }, [graphIndex, closeDetails]);

  const handleNavigateNode = useCallback((id: number) => {
    const node = graphIndex?.nodesById[id];
    if (!node) return;
    setSelectedName(node.name);
    setHiddenNames((names) => names.includes(node.name) ? names.filter((name) => name !== node.name) : names);
    if (!matchesFilters(node, options) || (repoFilter && repoFilter !== node.repo) ||
      (cyclesOnly && (graphIndex?.sccSizes.get(node.scc_id) ?? 0) < 2)) setDepth(1);
    else controllerRef.current?.focusNode(id);
    if (window.innerWidth <= 760) setExplorerOpen(false);
    setSearchQuery("");
  }, [graphIndex, options, repoFilter, cyclesOnly]);

  // Mount graph renderer once per loaded snapshot; never rebuild on UI interactions.
  useEffect(() => {
    if (!payload || !graphIndex || !canvasRef.current || !view) return;

    const initialVisual: VisualState = {
      motion: motion && !reduced,
      portrait,
      neighborhood: localPoints,
      theme,
      layoutMode,
      sizeMetric,
      colorMode,
      edgesMode,
      showOptEdges,
      cyclesOnly,
      view,
      ungrouped: t.ungrouped,
      selectedId,
      hoveredId: hoverEv.id,
      searchMatchIds,
      whatIfActive,
    };

    const callbacks = {
      onSelectNode: (id: number | null, shiftKey: boolean) => {
        setHoverEv({ id: null, x: 0, y: 0 });
        if (id !== null && shiftKey) {
          handleToggleWhatIfTarget(id);
          return;
        }
        if (id === null) closeDetails();
        else {
          setSearchQuery("");
          setSelectedName(graphIndex.nodesById[id]?.name ?? null);
          if (window.innerWidth <= 760) setExplorerOpen(false);
        }
      },
      onDoubleClickNode: (id: number) => {
        setHoverEv({ id: null, x: 0, y: 0 });
        setSearchQuery("");
        setSelectedName(graphIndex.nodesById[id]?.name ?? null);
        setDepth(1);
      },
      onHoverNode: (ev: HoverEvent) => setHoverEv(ev),
    };

    let controller: GraphViewController;
    try {
      controller = new SigmaController(
        canvasRef.current,
        payload,
        initialVisual,
        callbacks,
      );
      setFallbackActive(false);
    } catch {
      controller = new Canvas2DController(
        canvasRef.current,
        payload,
        initialVisual,
        callbacks,
      );
      setFallbackActive(true);
    }
    controllerRef.current = controller;

    return () => {
      controller.destroy();
      controllerRef.current = null;
    };
    // Intentionally recreate renderer only when underlying dataset changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [payload, graphIndex]);

  // Push lightweight visual state updates into reducers without rebuilding Graphology.
  useEffect(() => {
    if (!view) return;
    controllerRef.current?.updateState({
      motion: motion && !reduced,
      portrait,
      neighborhood: localPoints,
      theme,
      layoutMode,
      sizeMetric,
      colorMode,
      edgesMode,
      showOptEdges,
      cyclesOnly,
      view,
      ungrouped: t.ungrouped,
      selectedId,
      hoveredId: hoverEv.id,
      searchMatchIds,
      whatIfActive,
    });
  }, [
    motion,
    reduced,
    portrait,
    localPoints,
    theme,
    layoutMode,
    sizeMetric,
    colorMode,
    edgesMode,
    explicitOnly,
    showOptEdges,
    cyclesOnly,
    view,
    t.ungrouped,
    selectedId,
    hoverEv.id,
    searchMatchIds,
    traceResult,
    whatIfResult,
    whatIfActive,
  ]);

  useEffect(() => {
    if (selectedId === null) controllerRef.current?.fitView();
  }, [options.group, options.minimum, options.maximum, cyclesOnly, explicitOnly, repoFilter, hiddenNames]);

  // Keyboard shortcuts: '/' focuses search, 'Escape' clears selection or search.
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (virtual !== null) return;
      const target = ev.target as HTMLElement | null;
      const inInput =
        target !== null &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT");

      if (ev.key === "/" && !inInput) {
        ev.preventDefault();
        searchInputRef.current?.focus();
      } else if (ev.key === "Escape") {
        if (searchQuery) {
          setSearchQuery("");
        } else if (localPoints) {
          setDepth(0);
        } else if (selectedId !== null) {
          closeDetails();
        } else {
          setExplorerOpen(false);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [searchQuery, selectedId, localPoints, closeDetails, virtual]);

  const selectedNode =
    selectedId !== null && graphIndex ? (graphIndex.nodesById[selectedId] ?? null) : null;
  const hoveredNode =
    hoverEv.id !== null && graphIndex ? (graphIndex.nodesById[hoverEv.id] ?? null) : null;

  return (
    <div class="app-shell" data-theme={theme}>
      <TopBar
        t={t}
        locale={locale}
        onToggleLocale={() => setLocale((prev) => (prev === "en" ? "zh" : "en"))}
        theme={theme}
        onToggleTheme={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
        summary={payload?.summary ?? null}
        offlineMode={offlineMode}
        searchInputRef={searchInputRef}
        searchQuery={searchQuery}
        searchResults={searchResults}
        onSearchChange={setSearchQuery}
        onSelectSearchMatch={handleNavigateNode}
        layoutMode={layoutMode}
        onLayoutChange={(mode) => { setDepth(0); setLayoutMode(mode); }}
        sizeMetric={sizeMetric}
        onSizeMetricChange={setSizeMetric}
        colorMode={colorMode}
        onColorModeChange={setColorMode}
        edgesMode={edgesMode}
        onEdgesModeChange={setEdgesMode}
        repoFilter={repoFilter}
        onRepoFilterChange={(repo) => { closeDetails(); setRepoFilter(repo); }}
        options={options}
        levels={levels}
        groups={groups}
        hidden={hiddenNames}
        onRestore={restore}
        onOptions={(next) => {
          if (next.hubLimit === options.hubLimit) closeDetails();
          setOptions(next);
        }}
        onReset={resetFilters}
        virtualCount={virtualNodes.length}
        onVirtual={() => setVirtual("")}
        explicitOnly={explicitOnly}
        onToggleExplicitOnly={() => { closeDetails(); setExplicitOnly((v) => !v); }}
        showOptEdges={showOptEdges}
        onToggleOptEdges={() => setShowOptEdges((v) => !v)}
        cyclesOnly={cyclesOnly}
        onToggleCyclesOnly={() => { closeDetails(); setCyclesOnly((v) => !v); }}
        onReload={() => void handleReload()}
        reloading={reloading}
        explorerOpen={explorerOpen}
        onToggleExplorer={() => {
          if (window.innerWidth <= 1100 && selectedNode) {
            closeDetails();
            setExplorerOpen(true);
          } else setExplorerOpen((open) => !open);
        }}
        whatIfCount={whatIfTargets.length}
        onOpenWhatIf={() => {
          if (window.innerWidth <= 1100) closeDetails();
          setExplorerOpen(true);
          setExplorerTab("whatif");
        }}
      />

      {errorMsg && (
        <div class="banner banner-error">
          <span>
            {t.loadFailed}: {errorMsg}
          </span>
          {!offlineMode && (
            <button type="button" class="btn" onClick={() => void loadGraphFromServer()}>
              {t.retry}
            </button>
          )}
        </div>
      )}

      {payload && payload.warnings.length > 0 && (
        <div class="banner banner-warn">
          <span>
            {payload.warnings.length} {t.parserWarnings}: {payload.warnings[0]}
          </span>
        </div>
      )}

      {missingNames.length > 0 && (
        <div class="banner" role="status">
          <span>{t.missing} · {missingNames.join(", ")}</span>
          <button class="btn" onClick={() => setMissingNames([])}>{t.close}</button>
        </div>
      )}

      <main class="workspace">
        <div class="graph-area">
          <div ref={canvasRef} class="canvas-host" data-layout={depth ? "radial" : layoutMode} />
          <div class="scope-bar">
            {selectedNode ? (
              <>
                <button aria-pressed={!depth} onClick={() => setDepth(0)}>{t.fullGraph}</button>
                <button aria-pressed={depth === 1} onClick={() => setDepth(1)}>{t.oneHop}</button>
                <button aria-pressed={depth === 2} onClick={() => setDepth(2)}>{t.twoHops}</button>
                {localPoints && <span>{localPoints.size} {t.pkgs}</span>}
              </>
            ) : <span>{{ radial: t.graphTitle, lr: `${t.levels} →`, tb: `${t.levels} ↓`,
              force: t.layoutForce, repo: t.layoutRepo, group: t.layoutGroup }[layoutMode]}
              {view && ` · ${view.visible.size.toLocaleString()}`}</span>}
            {!!hiddenNames.length && <button class="restore-hidden" onClick={() => restore(null)}>
              ↶ {t.restore} ({hiddenNames.length})
            </button>}
          </div>
          {view && !view.visible.size && !!payload?.nodes.length && <div class="empty-graph">
            {t.noMatchingPackages}<button class="link" onClick={resetFilters}>{t.resetFilters}</button>
          </div>}
          {payload && <>
            <LegendBar t={t} theme={theme} colorMode={colorMode}
              focused={!!selectedNode && !searchMatchIds.size} secondary={!!view?.second.size}
              repos={payload.summary.repos} whatIfActive={whatIfActive} />
            <div class="zoom-controls">
              <button class="motion-toggle" title={t.nodeMotion} aria-label={t.nodeMotion}
                aria-pressed={motion && !reduced} disabled={reduced} onClick={() => setMotion(!motion)}>
                <svg width="16" height="16" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
                  {motion && !reduced ? <path d="M7 5v10m6-10v10"/> : <path d="M6 4l9 6-9 6z" stroke-linejoin="round"/>}
                </svg>
              </button>
              <button title={t.zoomIn} onClick={() => controllerRef.current?.zoomIn()}>+</button>
              <button title={t.zoomOut} onClick={() => controllerRef.current?.zoomOut()}>−</button>
              <button title={t.resetZoom} onClick={() => controllerRef.current?.fitView()}>{t.fitView}</button>
            </div>
            {fallbackActive && <span class="renderer" title={t.webglFallbackNotice}>Canvas 2D</span>}
          </>}
        </div>

        {loading && <div class="loading-overlay">{t.loadingGraph}</div>}

        {explorerOpen && payload && graphIndex && (
          <ExplorerDrawer
            t={t}
            theme={theme}
            tab={explorerTab}
            onTabChange={setExplorerTab}
            nodes={explorerTab === "rankings" && rankedNodes ? rankedNodes : payload.nodes}
            summary={payload.summary}
            colorMode={colorMode}
            index={graphIndex}
            sizeMetric={sizeMetric}
            selectedId={selectedId}
            explicitOnly={explicitOnly}
            repoFilter={repoFilter}
            targets={whatIfTargets}
            cascade={whatIfCascade}
            whatIfResult={whatIfResult}
            nosave={nosave}
            onToggleNosave={() => setNosave((value) => !value)}
            verifyCommand={async () => {
              if (!simulation || !whatIfResult) return false;
              try {
                const result = await simulation();
                return result.suggested_command === whatIfResult.suggested_command;
              } catch (error) {
                reportError(error);
                return false;
              }
            }}
            onToggleCascade={() => setWhatIfCascade((v) => !v)}
            onToggleTarget={handleToggleWhatIfTarget}
            onClearTargets={() => setTargetNames([])}
            onNavigateNode={handleNavigateNode}
            onClose={() => setExplorerOpen(false)}
          />
        )}

        {selectedNode && graphIndex && (
          <PackageDrawer
            key={selectedNode.name}
            t={t}
            node={selectedNode}
            virtualGroups={virtualByNode.get(selectedNode.id) ?? []}
            onVirtual={setVirtual}
            onHide={() => {
              setHiddenNames((names) => [...names, selectedNode.name]);
              setHoverEv({ id: null, x: 0, y: 0 });
              closeDetails();
            }}
            index={graphIndex}
            trace={traceResult}
            traceIncludeOpt={traceIncludeOpt}
            onToggleTraceOpt={() => setTraceIncludeOpt((v) => !v)}
            inWhatIf={whatIfTargets.includes(selectedNode.id)}
            onToggleWhatIfTarget={handleToggleWhatIfTarget}
            onNavigateNode={handleNavigateNode}
            onClose={closeDetails}
            depth={depth}
            onDepth={setDepth}
            targets={whatIfTargets}
            cascade={whatIfCascade}
            preview={whatIfResult}
          />
        )}

        {hoveredNode && graphIndex && (
          <HoverTooltip
            t={t}
            theme={theme}
            node={hoveredNode}
            index={graphIndex}
            x={hoverEv.x}
            y={hoverEv.y}
          />
        )}

      </main>
      {virtual !== null && payload && <VirtualGraph t={t} nodes={payload.nodes}
        groups={virtualNodes} initial={virtual} onClose={() => setVirtual(null)}
        onNavigate={(id) => { setVirtual(null); handleNavigateNode(id); }} />}
    </div>
  );
}
