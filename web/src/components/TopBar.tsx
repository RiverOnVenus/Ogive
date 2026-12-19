import type { RefObject } from "preact";
import { useEffect, useRef, useState } from "preact/hooks";
import type { Locale, Messages } from "../i18n";
import type {
  ApiNode,
  ColorMode,
  EdgeDisplayMode,
  GraphSummary,
  LayoutMode,
  SizeMetricKey,
  ThemeMode,
} from "../types";
import { formatBytes } from "../utils/format";
import type { GraphFilters } from "../graph/view";

interface TopBarProps {
  t: Messages;
  locale: Locale;
  onToggleLocale: () => void;
  theme: ThemeMode;
  onToggleTheme: () => void;
  summary: GraphSummary | null;
  offlineMode: boolean;
  searchInputRef: RefObject<HTMLInputElement>;
  searchQuery: string;
  searchResults: ApiNode[];
  onSearchChange: (value: string) => void;
  onSelectSearchMatch: (id: number) => void;
  layoutMode: LayoutMode;
  onLayoutChange: (mode: LayoutMode) => void;
  sizeMetric: SizeMetricKey;
  onSizeMetricChange: (metric: SizeMetricKey) => void;
  colorMode: ColorMode;
  onColorModeChange: (mode: ColorMode) => void;
  edgesMode: EdgeDisplayMode;
  onEdgesModeChange: (mode: EdgeDisplayMode) => void;
  repoFilter: string | null;
  onRepoFilterChange: (repo: string | null) => void;
  explicitOnly: boolean;
  onToggleExplicitOnly: () => void;
  showOptEdges: boolean;
  onToggleOptEdges: () => void;
  cyclesOnly: boolean;
  onToggleCyclesOnly: () => void;
  onReload: () => void;
  reloading: boolean;
  explorerOpen: boolean;
  onToggleExplorer: () => void;
  whatIfCount: number;
  onOpenWhatIf: () => void;
  options: GraphFilters;
  levels: number[];
  groups: string[];
  hidden: string[];
  onRestore: (name: string | null) => void;
  onOptions: (value: GraphFilters) => void;
  onReset: () => void;
  virtualCount: number;
  onVirtual: () => void;
}

export function TopBar(props: TopBarProps) {
  const { t } = props;
  const [cursor, setCursor] = useState(0);
  const [searchOpen, setSearchOpen] = useState(false);
  const panel = useRef<HTMLDetailsElement>(null);
  const search = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const dismiss = (event: PointerEvent) => {
      if (!(event.target instanceof Node)) return;
      if (panel.current && !panel.current.contains(event.target)) panel.current.open = false;
      if (!search.current?.contains(event.target)) setSearchOpen(false);
    };
    document.addEventListener("pointerdown", dismiss);
    return () => document.removeEventListener("pointerdown", dismiss);
  }, []);

  const handleSearchKeyDown = (ev: KeyboardEvent) => {
    const count = props.searchResults.length;
    if ((ev.key === "ArrowDown" || ev.key === "ArrowUp") && count > 0) {
      ev.preventDefault();
      const next = (cursor + (ev.key === "ArrowDown" ? 1 : -1) + count) % count;
      setCursor(next);
      setSearchOpen(true);
      document.getElementById(`match-${next}`)?.scrollIntoView({ block: "nearest" });
    } else if (ev.key === "Enter" && count > 0) {
      ev.preventDefault();
      props.onSelectSearchMatch(props.searchResults[Math.min(cursor, count - 1)]!.id);
      props.searchInputRef.current?.blur();
    } else if (ev.key === "Escape") {
      ev.stopPropagation();
      props.onSearchChange("");
      props.searchInputRef.current?.blur();
    }
  };

  const { options, levels } = props;
  const filters = Number(props.explicitOnly) + Number(props.cyclesOnly) +
    Number(props.showOptEdges) + Number(!!props.repoFilter) + Number(options.group !== null) +
    Number(options.minimum > 0 || options.maximum !== null) + Number(!!props.hidden.length);

  return (
    <header class="topbar">
      <div class="brand">
        <svg width="30" height="30" viewBox="0 0 32 32" fill="none" aria-hidden="true">
          <circle cx="16" cy="16" r="13" stroke="currentColor" stroke-width="2"/>
          <ellipse cx="16" cy="16" rx="6" ry="13" transform="rotate(38 16 16)" stroke="currentColor" stroke-width="2"/>
          <circle cx="26" cy="8" r="4" fill="var(--accent)" stroke="var(--panel)" stroke-width="1.5"/>
        </svg>
        <span>Ogive</span>
        {props.offlineMode && <span class="pill pill-offline">{t.offlineSnapshot}</span>}
      </div>
      <button class="icon-btn" aria-pressed={props.explorerOpen} title={t.explorer} onClick={props.onToggleExplorer}>
        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
          <rect x="3" y="4" width="18" height="16" rx="3"/><path d="M10 4v16"/>
        </svg>
      </button>
      <div class="search-wrap" ref={search}>
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <circle cx="10" cy="10" r="6.5"/><path d="m15 15 6 6"/>
        </svg>
        <input
          ref={props.searchInputRef}
          class="search-input"
          type="text"
          value={props.searchQuery}
          placeholder={t.searchPlaceholder}
          aria-label={t.searchPlaceholder}
          onFocus={() => setSearchOpen(true)}
          onInput={(ev) => { setCursor(0); setSearchOpen(true); props.onSearchChange(ev.currentTarget.value); }}
          onKeyDown={handleSearchKeyDown}
        />
        <span class="search-kbd">/</span>
        {searchOpen && props.searchQuery.trim().length > 0 && (
          <div class="search-dropdown">
            {props.searchResults.length === 0 ? (
              <div class="search-item muted">{t.noMatchingPackages}</div>
            ) : (
              props.searchResults.map((node, position) => (
                <button
                  id={`match-${position}`}
                  data-active={cursor === position}
                  key={node.id}
                  type="button"
                  class="search-item"
                  onClick={() => props.onSelectSearchMatch(node.id)}
                >
                  <span>{node.name}</span>
                  <span class="search-item-meta">
                    {node.repo} · {formatBytes(node.metrics.exclusive_size)}
                  </span>
                </button>
              ))
            )}
          </div>
        )}
      </div>

      <div class="topbar-spacer" />
      <button class="btn simulation-btn" onClick={props.onOpenWhatIf}>
        {t.whatIf} {props.whatIfCount > 0 && <strong>{props.whatIfCount}</strong>}
      </button>
      <details ref={panel} class="view-menu" onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          event.currentTarget.open = false;
          event.currentTarget.querySelector("summary")?.focus();
        }
      }}>
        <summary class="btn">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
            <path d="M3 7h5m5 0h8M3 17h9m5 0h4"/><circle cx="10" cy="7" r="2.5"/><circle cx="15" cy="17" r="2.5"/>
          </svg>
          {t.view}{filters > 0 && <strong>{filters}</strong>}
        </summary>
        <div class="view-options">
      <span>{t.layoutLabel}</span>
      <select
        class="select-input"
        aria-label={t.layoutLabel}
        title={t.layoutLabel}
        value={props.layoutMode}
        onChange={(ev) =>
          props.onLayoutChange((ev.currentTarget as HTMLSelectElement).value as LayoutMode)
        }
      >
        <option value="radial">{t.layoutRadial}</option>
        <option value="lr">{t.layoutLr}</option>
        <option value="tb">{t.layoutTb}</option>
        <option value="force">{t.layoutForce}</option>
        <option value="repo">{t.layoutRepo}</option>
        <option value="group">{t.layoutGroup}</option>
      </select>

      <span>{t.sizeLabel}</span>
      <select
        class="select-input"
        aria-label={t.sizeLabel}
        title={t.sizeLabel}
        value={props.sizeMetric}
        onChange={(ev) =>
          props.onSizeMetricChange(
            (ev.currentTarget as HTMLSelectElement).value as SizeMetricKey,
          )
        }
      >
        <option value="exclusive_size">{t.metricExclusive}</option>
        <option value="isize">{t.metricInstalled}</option>
        <option value="cssize">{t.metricCssize}</option>
        <option value="csize">{t.metricCsize}</option>
        <option value="shared_apportioned_size">{t.metricShared}</option>
      </select>

      <span>{t.edgesLabel}</span>
      <select
        class="select-input"
        aria-label={t.edgesLabel}
        title={t.edgesLabel}
        value={props.edgesMode}
        onChange={(ev) =>
          props.onEdgesModeChange(
            (ev.currentTarget as HTMLSelectElement).value as EdgeDisplayMode,
          )
        }
      >
        <option value="focus">{`${t.edgesLabel}: ${t.edgesFocus}`}</option>
        <option value="all">{`${t.edgesLabel}: ${t.edgesAll}`}</option>
        <option value="off">{`${t.edgesLabel}: ${t.edgesOff}`}</option>
      </select>

      <span>{t.colorLabel}</span>
      <select
        class="select-input"
        aria-label={t.colorLabel}
        title={t.colorLabel}
        value={props.colorMode}
        onChange={(ev) =>
          props.onColorModeChange((ev.currentTarget as HTMLSelectElement).value as ColorMode)
        }
      >
        <option value="repo">{t.colorRepo}</option>
        <option value="reason">{t.colorReason}</option>
      </select>

      {props.summary && props.summary.repos.length > 0 && <>
        <span>{t.repoLabel}</span>
        <select
          class="select-input"
          aria-label={t.repoLabel}
          title={t.repoLabel}
          value={props.repoFilter ?? ""}
          onChange={(ev) => {
            const v = (ev.currentTarget as HTMLSelectElement).value;
            props.onRepoFilterChange(v === "" ? null : v);
          }}
        >
          <option value="">
            {t.allRepos} ({props.summary.total_packages})
          </option>
          {props.summary.repos.map((r) => (
            <option key={r.name} value={r.name}>
              {r.name} ({r.count})
            </option>
          ))}
        </select>
      </>}

      <span>{t.groupFilter}</span>
      <select class="select-input" aria-label={t.groupFilter} value={options.group ?? "*"}
        onChange={(ev) => props.onOptions({ ...options, group: ev.currentTarget.value === "*" ? null : ev.currentTarget.value })}>
        <option value="*">{t.allRepos}</option>
        <option value="">{t.ungrouped}</option>
        {props.groups.map((group) => <option key={group} value={group}>{group}</option>)}
      </select>
      <span>{t.levels}</span>
      <div class="level-pickers">
        <select class="select-input" aria-label={`${t.levels} ≥`} value={options.minimum}
          onChange={(ev) => props.onOptions({ ...options, minimum: Number(ev.currentTarget.value) })}>
          {levels.map((level) => <option key={level} value={level}
            disabled={options.maximum !== null && level > options.maximum}>{level}</option>)}
        </select>
        <span>–</span>
        <select class="select-input" aria-label={`${t.levels} ≤`} value={options.maximum ?? ""}
          onChange={(ev) => props.onOptions({ ...options, maximum: ev.currentTarget.value === "" ? null : Number(ev.currentTarget.value) })}>
          <option value="">{t.unlimited}</option>
          {levels.map((level) => <option key={level} value={level} disabled={level < options.minimum}>{level}</option>)}
        </select>
      </div>
      <span>{t.limit}</span>
      <select class="select-input" aria-label={t.limit} title={t.limitHint} value={options.hubLimit}
        onChange={(ev) => props.onOptions({ ...options, hubLimit: Number(ev.currentTarget.value) })}>
        {[25, 50, 100, 250, 0].map((limit) => <option key={limit} value={limit}>{limit || t.unlimited}</option>)}
      </select>
      <small class="limit-hint">{t.limitHint}</small>
      <div class="filter-row">
      <button
        type="button"
        class={`btn ${props.explicitOnly ? "btn-active" : ""}`}
        onClick={props.onToggleExplicitOnly}
      >
        {t.filterExplicitOnly}
      </button>

      <button
        type="button"
        class={`btn ${props.cyclesOnly ? "btn-active" : ""}`}
        onClick={props.onToggleCyclesOnly}
      >
        {t.filterCycles}
      </button>

      <button
        type="button"
        class={`btn ${props.showOptEdges ? "btn-active" : ""}`}
        onClick={props.onToggleOptEdges}
      >
        {t.filterOptEdges}
      </button>

      </div>
      <div class="between view-actions">
        <button class="link" onClick={() => {
          if (panel.current) panel.current.open = false;
          props.onVirtual();
        }}>{t.virtual} ({props.virtualCount}) ↗</button>
        <button class="link" onClick={props.onReset}>{t.resetFilters}</button>
      </div>
      {props.hidden.length > 0 && <div class="hidden-list">
        <div class="between"><span>{t.hidden} ({props.hidden.length})</span>
          <button class="link" onClick={() => props.onRestore(null)}>{t.restore}</button>
        </div>
        <div class="chip-list">{props.hidden.map((name) =>
          <button key={name} class="chip" onClick={() => props.onRestore(name)}>↶ {name}</button>)}</div>
      </div>}
      </div>
      </details>
      <div class="utility">
      {!props.offlineMode && (
        <button type="button" class="icon-btn" title={t.reload} disabled={props.reloading} onClick={props.onReload}>
          <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
            <path d="M20 11a8 8 0 1 0-2 6M20 4v7h-7"/>
          </svg>
        </button>
      )}

      <button
        type="button"
        class="icon-btn"
        onClick={props.onToggleTheme}
        title={props.theme === "light" ? t.themeDark : t.themeLight}
      >
        <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
          <circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0 0 18Z" fill="currentColor"/>
        </svg>
      </button>

      <button type="button" class="icon-btn" onClick={props.onToggleLocale}>
        {props.locale === "en" ? "中文" : "EN"}
      </button>
      </div>
    </header>
  );
}
