interface LabelBox {
  id: number;
  left: number;
  right: number;
  centerY: number;
  order: number;
}

export class LabelPlacement {
  private readonly rows = new Map<number, { left: number; right: number }[]>();
  private readonly hitRows = new Map<number, LabelBox[]>();
  private nextOrder = 0;

  clear() {
    this.rows.clear();
    this.hitRows.clear();
    this.nextOrder = 0;
  }

  record(id: number, left: number, centerY: number, width: number) {
    const box: LabelBox = { id, left, right: left + width, centerY, order: this.nextOrder++ };
    const row = Math.floor(centerY / 18);
    const list = this.hitRows.get(row);
    if (list) list.push(box);
    else this.hitRows.set(row, [box]);
  }

  hit(x: number, y: number) {
    let match: number | null = null;
    let bestOrder = -1;
    const first = Math.floor((y - 8) / 18);
    const last = Math.floor((y + 8) / 18);
    for (let row = first; row <= last; row += 1) {
      const list = this.hitRows.get(row);
      if (!list) continue;
      for (let i = 0; i < list.length; i += 1) {
        const label = list[i]!;
        if (label.order > bestOrder && x >= label.left - 2 && x <= label.right + 2 && Math.abs(y - label.centerY) <= 8) {
          match = label.id;
          bestOrder = label.order;
        }
      }
    }
    return match;
  }

  place(centerX: number, centerY: number, radius: number, width: number, viewport: number) {
    const first = Math.floor((centerY - 9) / 18);
    const last = Math.floor((centerY + 9) / 18);
    const candidates = [centerX + radius + 6, centerX - radius - width - 6];
    for (const left of candidates) {
      const right = left + width;
      if (left < 4 || right > viewport - 4) continue;
      const overlaps = (row: number) => this.rows.get(row)?.some(
        (label) => label.left < right + 6 && label.right > left - 6,
      );
      if (overlaps(first) || overlaps(last)) continue;
      for (const row of [first, last]) {
        const labels = this.rows.get(row) ?? [];
        labels.push({ left, right });
        this.rows.set(row, labels);
      }
      return left;
    }
    return null;
  }
}

export class ClickTarget {
  private first: { id: number; x: number; y: number } | null = null;

  select(id: number | null, x: number, y: number, double: boolean) {
    const first = this.first;
    this.first = double || id === null ? null : { id, x, y };
    if (double && first && Math.hypot(x - first.x, y - first.y) <= 8) {
      return { id: first.id, double: true };
    }
    return { id, double: false };
  }
}
