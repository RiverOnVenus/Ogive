import {
  SIM_ROLE_COLORS,
  getRepoColor,
  getThemePalette,
} from "../graph/colors";
import type { Messages } from "../i18n";
import type { ColorMode, RepoSummary, ThemeMode } from "../types";

interface LegendBarProps {
  t: Messages;
  theme: ThemeMode;
  colorMode: ColorMode;
  repos: RepoSummary[];
  whatIfActive: boolean;
  focused: boolean;
  secondary: boolean;
}

export function LegendBar(props: LegendBarProps) {
  const { t, theme } = props;
  const palette = getThemePalette(theme);

  if (props.whatIfActive) {
    const items: Array<{ label: string; color: string }> = [
      { label: t.legendTarget, color: SIM_ROLE_COLORS.target },
      { label: t.legendCascade, color: SIM_ROLE_COLORS.cascade_removed },
      { label: t.legendReclaimed, color: SIM_ROLE_COLORS.reclaimed_dep },
      { label: t.legendBlockedDep, color: SIM_ROLE_COLORS.blocked_dep },
      { label: t.legendBlockedTarget, color: SIM_ROLE_COLORS.blocked_target },
    ];
    return (
      <div class="legend-bar">
        {items.map((item) => (
          <span key={item.label} class="legend-item">
            <span class="legend-swatch" style={{ background: item.color }} />
            <span>{item.label}</span>
          </span>
        ))}
      </div>
    );
  }

  if (props.focused) {
    return <div class="legend-bar">
      <span class="legend-item"><span style={{ color: palette.edgeDep }}>→</span>{t.tooltipDepends}</span>
      <span class="legend-item"><span style={{ color: palette.edgeRev }}>←</span>{t.tooltipRequiredBy}</span>
      {props.secondary && <span class="legend-item">
        <span class="legend-swatch" style={{ background: palette.secondHop }} />{t.secondHop}
      </span>}
    </div>;
  }

  return (
    <div class="legend-bar">
      {props.colorMode === "repo" ? (
        props.repos.slice(0, 7).map((r) => (
          <span key={r.name} class="legend-item">
            <span
              class="legend-swatch"
              style={{ background: getRepoColor(r.name, theme) }}
            />
            <span>
              {r.name} ({r.count})
            </span>
          </span>
        ))
      ) : (
        <>
          <span class="legend-item">
            <span class="legend-swatch" style={{ background: palette.reasonExplicit }} />
            <span>{t.legendExplicit}</span>
          </span>
          <span class="legend-item">
            <span class="legend-swatch" style={{ background: palette.reasonDependency }} />
            <span>{t.legendDependency}</span>
          </span>
          <span class="legend-item">
            <span class="legend-swatch" style={{ background: palette.reasonOrphan }} />
            <span>{t.legendOrphan}</span>
          </span>
        </>
      )}
      <span class="shortcut">{t.shortcutHint}</span>
    </div>
  );
}
