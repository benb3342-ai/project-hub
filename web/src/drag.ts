// Dragging cards between and within lists, using the browser's own drag and drop. pick-up.ts does the same for
// fingers and keyboards.

import { type DragEvent, useState } from "react";

/** Anything with an id can be dragged. A screen only ever has one kind of card. */
interface Card {
  id: number;
}

/** The card being dragged. Browsers hide the dragged data until the drop, so it's kept here. */
let dragged: Card | null = null;

export const draggedId = () => dragged?.id ?? null;

/** `text` is what other programs get if the card is dropped there. */
export function dragProps(card: Card, enabled: boolean, text: string) {
  return {
    draggable: enabled,
    onDragStart(event: DragEvent) {
      dragged = card;
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", text);
    },
    onDragEnd() {
      dragged = null;
    },
  };
}

/** Makes a list accept cards. Each card in it needs a `data-item` attribute holding its id. */
export function useDropList<T extends Card>(cards: T[], onDrop: (card: T, beforeId: number | null) => void, accepts: (card: T) => boolean = () => true) {
  // The card the drop would land in front of: null for the end, undefined when nothing is over the list.
  const [target, setTarget] = useState<number | null | undefined>();

  function findTarget(event: DragEvent): number | null {
    const card = (event.target as Element).closest<HTMLElement>("[data-item]");
    if (!card) return null;
    const box = card.getBoundingClientRect();
    const index = cards.findIndex((other) => other.id === Number(card.dataset.item));
    const inTopHalf = event.clientY < box.top + box.height / 2;
    return (inTopHalf ? cards[index] : cards[index + 1])?.id ?? null;
  }

  return {
    target,
    listProps: {
      "data-drop": true,
      onDragOver(event: DragEvent) {
        if (!dragged || !accepts(dragged as T)) return;
        event.preventDefault();
        setTarget(findTarget(event));
      },
      onDragLeave(event: DragEvent) {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setTarget(undefined);
      },
      onDrop(event: DragEvent) {
        if (!dragged || !accepts(dragged as T)) return;
        event.preventDefault();
        const beforeId = findTarget(event);
        setTarget(undefined);
        if (beforeId !== dragged.id) onDrop(dragged as T, beforeId);
      },
    },
  };
}
