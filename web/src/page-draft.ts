// Saves what someone is writing in a wiki page every second or so, so that it isn't lost if the browser closes.

import { useEffect, useRef, useState } from "react";
import { api } from "./api";

export interface Draft {
  title: string;
  body: string;
  parent_id: number | null;
  /** The version they started from, so that nobody else's changes are replaced without them knowing. */
  version: number;
}

/** A draft as the server keeps it. */
export interface SavedDraft extends Draft {
  saved_at: string;
}

/** How long to wait after the last key before saving, and after a failure before trying again. */
const PAUSE = 1000;
const RETRY = 10_000;

/** What is being written in this tab, by person and page. Going to another screen and back carries straight on. */
const open = new Map<string, Draft>();

export type DraftStatus = "unchanged" | "waiting" | "saved" | "failed";

export function usePageDraft(pageId: number, accountId: number) {
  const name = `${accountId} ${pageId}`;
  const [draft, setDraft] = useState(open.get(name) ?? null);
  const [status, setStatus] = useState<DraftStatus>("unchanged");
  const timer = useRef<number | undefined>(undefined);
  const sending = useRef<Promise<unknown>>(Promise.resolve());

  function send() {
    clearTimeout(timer.current);
    timer.current = undefined;
    const latest = open.get(name);
    if (!latest) return;
    // One at a time, so that an older one can't arrive last.
    sending.current = sending.current.then(() => api("PUT", `/pages/${pageId}/draft`, latest)).then(
      () => open.get(name) === latest && setStatus("saved"),
      () => {
        if (open.get(name) !== latest) return;
        setStatus("failed");
        timer.current ??= window.setTimeout(send, RETRY);
      },
    );
  }

  useEffect(
    () => () => {
      // Leaving the page part-way through a pause.
      if (timer.current !== undefined) send();
    },
    [],
  );

  // Ask before closing the tab if the last few words haven't been saved.
  const isBehind = status === "waiting" || status === "failed";
  useEffect(() => {
    if (!isBehind) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [isBehind]);

  return {
    draft,
    status,
    /** Opens the editor, without saving anything yet. */
    start(from: Draft) {
      open.set(name, from);
      setStatus("unchanged");
      setDraft(from);
    },
    change(next: Draft) {
      open.set(name, next);
      setDraft(next);
      setStatus("waiting");
      clearTimeout(timer.current);
      timer.current = window.setTimeout(send, PAUSE);
    },
    /** Stops saving, and waits for any save on its way. Do this before saving the page itself. */
    async pause() {
      clearTimeout(timer.current);
      timer.current = undefined;
      await sending.current;
    },
    close() {
      clearTimeout(timer.current);
      timer.current = undefined;
      open.delete(name);
      setDraft(null);
    },
  };
}
