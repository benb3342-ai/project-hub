// The list of a wiki's pages, which people can drag into order and under one another.

import { type DragEvent, type KeyboardEvent, useEffect, useRef, useState } from "react";
import { dragProps, draggedId } from "./drag";
import type { PageSummary } from "./markdown";
import { Link } from "./router";

type Side = "before" | "inside" | "after";

interface Props {
  pages: PageSummary[];
  currentId: number | undefined;
  address: (id: number) => string;
  /** Leave out for people who can't move pages. */
  onMove?: (id: number, parentId: number | null, beforeId: number | null) => Promise<void>;
}

export function PageTree({ pages, currentId, address, onMove }: Props) {
  const [target, setTarget] = useState<{ id: number; side: Side } | null>(null);
  /** The page just moved with the keyboard. Changing level makes its link again, which loses the focus. */
  const movedByKey = useRef<number | null>(null);
  useEffect(() => {
    if (movedByKey.current) document.querySelector<HTMLElement>(`.wiki nav a[href="${address(movedByKey.current)}"]`)?.focus();
    movedByKey.current = null;
  }, [pages]);

  const childrenOf = (parent: number | null) => pages.filter((page) => page.parent_id === parent);

  /** Whether one page is another, or somewhere beneath it. */
  function isWithin(id: number | null, other: number): boolean {
    for (let page = pages.find((entry) => entry.id === id); page; page = pages.find((entry) => entry.id === page!.parent_id)) {
      if (page.id === other) return true;
    }
    return false;
  }

  /** The top and bottom of a name mean before and after it, and the middle means under it. */
  function sideOf(event: DragEvent): Side {
    const box = event.currentTarget.getBoundingClientRect();
    const through = (event.clientY - box.top) / box.height;
    return through < 0.3 ? "before" : through > 0.7 ? "after" : "inside";
  }

  function dropOn(page: PageSummary, id: number, side: Side) {
    if (side === "inside") return onMove!(id, page.id, null);
    if (side === "before") return onMove!(id, page.parent_id, page.id);
    const siblings = childrenOf(page.parent_id).filter((other) => other.id !== id);
    return onMove!(id, page.parent_id, siblings[siblings.findIndex((other) => other.id === page.id) + 1]?.id ?? null);
  }

  /** Alt and the arrow keys do the same as dragging. */
  function press(event: KeyboardEvent<HTMLAnchorElement>, page: PageSummary) {
    if (!event.altKey || !onMove) return;
    const siblings = childrenOf(page.parent_id);
    const index = siblings.indexOf(page);
    const parent = pages.find((other) => other.id === page.parent_id);
    const moves: Record<string, (() => Promise<void>) | undefined> = {
      ArrowUp: index > 0 ? () => onMove(page.id, page.parent_id, siblings[index - 1]!.id) : undefined,
      ArrowDown: index < siblings.length - 1 ? () => onMove(page.id, page.parent_id, siblings[index + 2]?.id ?? null) : undefined,
      ArrowRight: index > 0 ? () => onMove(page.id, siblings[index - 1]!.id, null) : undefined,
      ArrowLeft: parent ? () => dropOn(parent, page.id, "after") : undefined,
    };
    if (!(event.key in moves)) return;
    // Some of these would otherwise go back a page.
    event.preventDefault();
    const move = moves[event.key];
    if (!move) return;
    movedByKey.current = page.id;
    void move();
  }

  const branch = (parent: number | null) => {
    const children = childrenOf(parent);
    if (children.length === 0) return null;
    return (
      <ul>
        {children.map((page) => (
          <li key={page.id}>
            <Link
              href={address(page.id)}
              aria-current={page.id === currentId ? "page" : undefined}
              title={onMove && "Drag to move. Or hold Alt and press the arrow keys."}
              className={target?.id === page.id ? `drop-${target.side}` : undefined}
              {...dragProps(page, onMove !== undefined, page.title)}
              onKeyDown={(event) => press(event, page)}
              onDragOver={(event) => {
                const id = draggedId();
                // A page can't go inside itself.
                if (id === null || isWithin(page.id, id)) return;
                event.preventDefault();
                setTarget({ id: page.id, side: sideOf(event) });
              }}
              onDragLeave={() => setTarget(null)}
              onDrop={(event) => {
                const id = draggedId();
                setTarget(null);
                if (id === null || isWithin(page.id, id)) return;
                event.preventDefault();
                void dropOn(page, id, sideOf(event));
              }}
            >
              {page.title}
            </Link>
            {branch(page.id)}
          </li>
        ))}
      </ul>
    );
  };
  return branch(null);
}
