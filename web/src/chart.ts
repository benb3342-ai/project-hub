// Sums that the charts share.

import { type RefCallback, useCallback, useState } from "react";

/** Returns how wide an element is, and a `ref` to give it. Charts are drawn to fit, so their words stay the same size. */
export function useWidth(): [RefCallback<HTMLElement>, number] {
  const [width, setWidth] = useState(720);
  const ref = useCallback((element: HTMLElement | null) => {
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => entry && setWidth(Math.max(240, Math.round(entry.contentRect.width))));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return [ref, width];
}

/** Round numbers for the side of a chart, from 0 to at least `highest`. */
export function marksUpTo(highest: number): number[] {
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000].find((size) => highest / size <= 5) ?? Math.ceil(highest / 5);
  return Array.from({ length: Math.ceil(highest / step) + 1 }, (_, index) => index * step);
}

/** Whether to name a day under a chart, given how many days it has and how wide it is. */
export function isNamed(index: number, days: number, width: number): boolean {
  return index % Math.ceil(days / Math.max(2, Math.min(7, Math.floor(width / 80)))) === 0;
}

/** Written to at most one decimal place. */
export const round = (value: number) => Math.round(value * 10) / 10;
