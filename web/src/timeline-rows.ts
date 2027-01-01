// What the timeline draws, for the screen and for printing.

import type { Baseline, CriticalPath, Dependency, Item, Milestone } from "./api";

export interface TimelineData {
  dependencies: Dependency[];
  milestones: Milestone[];
  critical_path: CriticalPath;
  baselines: Baseline[];
}

export interface Row {
  item: Item;
  depth: number;
  start: string;
  end: string;
  /** True for an epic or feature with no dates of its own, drawn around what it contains. */
  isSummary: boolean;
}

/** Lists dated work in tree order, with each item under its parent. */
export function buildRows(items: Item[]): Row[] {
  const known = new Set(items.map((item) => item.id));
  const childrenOf = Map.groupBy(items, (item) => (item.parent_id !== null && known.has(item.parent_id) ? item.parent_id : null));
  function visit(item: Item, depth: number): Row[] {
    const below = (childrenOf.get(item.id) ?? []).flatMap((child) => visit(child, depth + 1));
    const start = item.start_date ?? item.due_date;
    const end = item.due_date ?? item.start_date;
    if (start && end) return [{ item, depth, start, end, isSummary: false }, ...below];
    if (below.length === 0) return [];
    const starts = below.map((row) => row.start).sort();
    const ends = below.map((row) => row.end).sort();
    return [{ item, depth, start: starts[0]!, end: ends.at(-1)!, isSummary: true }, ...below];
  }
  return (childrenOf.get(null) ?? []).flatMap((item) => visit(item, 0));
}
