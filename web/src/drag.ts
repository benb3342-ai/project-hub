// Dragging cards between and within lists, using the browser's own drag and drop.

import { type DragEvent, useState } from "react";
import type { Item } from "./api";

/** The card being dragged. Browsers hide the dragged data until the drop, so it's kept here. */
let dragged: Item | null = null;

export function dragProps(item: Item, enabled: boolean) {
  return {
    draggable: enabled,
    onDragStart(event: DragEvent) {
      dragged = item;
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", `${item.key} ${item.title}`);
    },
    onDragEnd() {
      dragged = null;
    },
  };
}

/** Makes a list accept cards. Each card in it needs a `data-item` attribute holding its id. */
export function useDropList(items: Item[], onDrop: (item: Item, beforeId: number | null) => void) {
  // The card the drop would land in front of: null for the end, undefined when nothing is over the list.
  const [target, setTarget] = useState<number | null | undefined>();

  function findTarget(event: DragEvent): number | null {
    const card = (event.target as Element).closest<HTMLElement>("[data-item]");
    if (!card) return null;
    const box = card.getBoundingClientRect();
    const index = items.findIndex((item) => item.id === Number(card.dataset.item));
    const inTopHalf = event.clientY < box.top + box.height / 2;
    return (inTopHalf ? items[index] : items[index + 1])?.id ?? null;
  }

  return {
    target,
    listProps: {
      onDragOver(event: DragEvent) {
        if (!dragged) return;
        event.preventDefault();
        setTarget(findTarget(event));
      },
      onDragLeave(event: DragEvent) {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setTarget(undefined);
      },
      onDrop(event: DragEvent) {
        if (!dragged) return;
        event.preventDefault();
        const beforeId = findTarget(event);
        setTarget(undefined);
        if (beforeId !== dragged.id) onDrop(dragged, beforeId);
      },
    },
  };
}
