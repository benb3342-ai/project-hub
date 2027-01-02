// What the timeline draws, for the screen and for printing.

import type { Baseline, CriticalPath, Dependency, Item, Milestone, Timing, WhatIf, WhatIfPlan } from "./api";

export interface TimelineData {
  dependencies: Dependency[];
  milestones: Milestone[];
  critical_path: CriticalPath;
  baselines: Baseline[];
  what_if_plans: WhatIfPlan[];
  /** The what-if plan that is showing, if any. */
  what_if: WhatIf | null;
}

/** What a bar needs to know about its work. */
type Dated = Pick<Item, "id" | "parent_id" | "start_date" | "due_date">;

export interface Row<Work extends Dated = Item> {
  item: Work;
  depth: number;
  start: string;
  end: string;
  /** True for an epic or feature with no dates of its own, drawn around what it contains. */
  isSummary: boolean;
}

/** Lists dated work in tree order, with each item under its parent. */
export function buildRows<Work extends Dated>(items: Work[]): Row<Work>[] {
  const known = new Set(items.map((item) => item.id));
  const childrenOf = Map.groupBy(items, (item) => (item.parent_id !== null && known.has(item.parent_id) ? item.parent_id : null));
  function visit(item: Work, depth: number): Row<Work>[] {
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

export interface ArrowShape {
  line: string;
  tip: string;
}

/**
 * Draws an arrow from the work that comes first to the work that waits for it. Each is given as where its bar
 * starts and ends, and the middle of its row. `row` is how tall a row is.
 */
export function arrowBetween(kind: Timing, from: { left: number; right: number; middle: number }, to: { left: number; right: number; middle: number }, row: number): ArrowShape {
  const tipAt = (x: number, towards: 1 | -1) => `M${x - 6 * towards} ${to.middle - 4}L${x} ${to.middle}L${x - 6 * towards} ${to.middle + 4}z`;
  if (kind === "start_start") {
    const turn = Math.min(from.left, to.left) - 12;
    return { line: `M${from.left} ${from.middle}H${turn}V${to.middle}H${to.left - 2}`, tip: tipAt(to.left, 1) };
  }
  if (kind === "finish_finish") {
    const turn = Math.max(from.right, to.right) + 12;
    return { line: `M${from.right} ${from.middle}H${turn}V${to.middle}H${to.right + 2}`, tip: tipAt(to.right, -1) };
  }
  const turn = from.right + 6;
  const between = to.middle > from.middle ? to.middle - row / 2 : to.middle + row / 2;
  // Go straight across when there's room, and otherwise loop back between the rows.
  const line =
    to.left - turn >= 6
      ? `M${from.right} ${from.middle}H${turn}V${to.middle}H${to.left - 2}`
      : `M${from.right} ${from.middle}H${turn}V${between}H${to.left - 10}V${to.middle}H${to.left - 2}`;
  return { line, tip: tipAt(to.left, 1) };
}
