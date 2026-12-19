import { useEffect, useRef, useState } from "preact/hooks";
import type { VirtualGroup } from "../graph/view";
import type { Messages } from "../i18n";
import type { ApiNode } from "../types";

interface Props {
  t: Messages;
  nodes: ApiNode[];
  groups: VirtualGroup[];
  initial: string;
  onClose: () => void;
  onNavigate: (id: number) => void;
}

export function VirtualGraph({ t, nodes, groups, initial, onClose, onNavigate }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [selected, setSelected] = useState(initial);
  const [query, setQuery] = useState("");
  useEffect(() => {
    dialog.current?.showModal();
  }, []);
  const term = query.trim().toLowerCase();
  const matches = groups.filter((group) => group.requirement.toLowerCase().includes(term));
  const active = matches.find((group) => group.requirement === selected) ?? matches[0];
  const packages = (title: string, ids: Set<number>) => !!ids.size && <section>
    <div class="eyebrow">{title} · {ids.size}</div>
    {[...ids].map((id) => <button key={id} onClick={() => onNavigate(id)}>
      {nodes[id]?.name}<small>{nodes[id]?.repo}</small>
    </button>)}
  </section>;
  return <dialog ref={dialog} class="virtual-graph" aria-label={t.virtual}
    onCancel={onClose} onClick={(ev) => { if (ev.target === dialog.current) onClose(); }}>
    <div>
      <div class="between">
        <strong>{t.virtual} · {groups.length}</strong>
        <button class="icon-btn" aria-label={t.close} onClick={onClose}>×</button>
      </div>
      <div class="virtual-picker">
        <input type="search" class="select-input" placeholder={t.virtual} aria-label={t.virtual}
          value={query} onInput={(ev) => setQuery(ev.currentTarget.value)} />
        <select class="select-input" aria-label={t.virtual} value={active?.requirement ?? ""}
          onChange={(ev) => setSelected(ev.currentTarget.value)}>
          {matches.map((group) => <option key={group.requirement} value={group.requirement}>
            {group.requirement}
          </option>)}
        </select>
      </div>
      {active ? <div class="virtual-flow" key={active.requirement}>
        <div>{packages(t.consumers, active.consumers)}{packages(t.optional, active.optional)}</div>
        <span aria-hidden="true">→</span>
        <strong>{active.requirement}</strong>
        <span aria-hidden="true">→</span>
        <div>{packages(t.providers, active.providers)}</div>
      </div> : <p class="muted">{t.noVirtual}</p>}
    </div>
  </dialog>;
}
