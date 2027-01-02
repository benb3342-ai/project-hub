// Comments on a wiki page: about the whole page, or about words that someone selected.

import { type RefObject, useEffect, useRef, useState } from "react";
import { type Comment, api, messageOf } from "./api";
import { CommentView } from "./comments";
import { attachTo } from "./files";
import type { PageSummary } from "./markdown";
import { useProject } from "./project";
import { type Quote, findQuotes, selectedQuote } from "./quotes";
import { TextBox } from "./text-box";
import { Dialog, Form, Problem, count, textFrom } from "./ui";

export interface PageComment extends Comment, Quote {
  is_resolved: boolean;
}

/** Marks words on the page without changing it. Browsers too old to do so still show the comments below. */
function highlight(name: string, ranges: Range[]) {
  if (!("highlights" in CSS)) return;
  if (ranges.length > 0) CSS.highlights.set(name, new Highlight(...ranges));
  else CSS.highlights.delete(name);
}

interface Props {
  pageId: number;
  comments: PageComment[];
  /** Holds the page's text. */
  text: RefObject<HTMLDivElement | null>;
  /** Changes when the text does. */
  version: number;
  pages: PageSummary[];
  onChanged: () => Promise<void>;
}

export function PageComments({ pageId, comments, text, version, pages, onChanged }: Props) {
  const { account, canEdit, isAdmin } = useProject();
  const [ranges, setRanges] = useState(new Map<number, Range | null>());
  const [selected, setSelected] = useState<(Quote & { top: number; left: number }) | null>(null);
  const [quoting, setQuoting] = useState<Quote | null>(null);
  const [replyingTo, setReplyingTo] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const section = useRef<HTMLElement>(null);

  const threads = comments.filter((comment) => comment.parent_id === null);
  const open = threads.filter((comment) => !comment.is_resolved);
  const resolved = threads.filter((comment) => comment.is_resolved);
  const attach = (file: File) => attachTo(`/pages/${pageId}`, file);

  useEffect(() => {
    const about = comments.filter((comment) => comment.quote);
    const found = findQuotes(text.current!, about);
    setRanges(new Map(about.map((comment, index) => [comment.id, found[index]!])));
    highlight("commented", about.flatMap((comment, index) => (comment.is_resolved || !found[index] ? [] : [found[index]])));
    return () => {
      highlight("commented", []);
      highlight("chosen-words", []);
    };
  }, [comments, text, version, pages]);

  // Offers to comment on whatever words are selected.
  useEffect(() => {
    if (!canEdit) return;
    const look = () => {
      const chosen = text.current && selectedQuote(text.current);
      if (!chosen) return setSelected(null);
      const words = chosen.range.getBoundingClientRect();
      const frame = text.current!.getBoundingClientRect();
      setSelected({ quote: chosen.quote, place: chosen.place, top: words.bottom - frame.top + 6, left: Math.max(0, Math.min(words.left - frame.left, frame.width - 110)) });
    };
    document.addEventListener("selectionchange", look);
    return () => document.removeEventListener("selectionchange", look);
  }, [canEdit, text]);

  // Pressing highlighted words goes to the comment about them.
  useEffect(() => {
    const page = text.current!;
    const go = (event: MouseEvent) => {
      if ((event.target as Element).closest("a, button") || !window.getSelection()?.isCollapsed) return;
      const isOn = (range: Range | null | undefined) =>
        [...(range?.getClientRects() ?? [])].some((box) => event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom);
      const comment = open.find(({ id }) => isOn(ranges.get(id)));
      if (!comment) return;
      highlight("chosen-words", [ranges.get(comment.id)!]);
      const thread = section.current!.querySelector<HTMLElement>(`[data-thread="${comment.id}"]`);
      thread?.scrollIntoView({ block: "center" });
      thread?.focus({ preventScroll: true });
    };
    page.addEventListener("click", go);
    return () => page.removeEventListener("click", go);
  }, [open, ranges, text]);

  function showWords(range: Range) {
    highlight("chosen-words", [range]);
    range.startContainer.parentElement?.scrollIntoView({ block: "center" });
  }

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await onChanged().catch(() => {});
  }

  async function add(body: string, about: Partial<Quote> & { parent_id?: number }) {
    await api("POST", `/pages/${pageId}/comments`, { body, ...about });
    await onChanged();
  }

  const view = (comment: PageComment) => (
    <CommentView
      key={comment.id}
      comment={comment}
      canChange={canEdit && comment.user_id === account.id}
      canDelete={canEdit && (isAdmin || comment.user_id === account.id)}
      pages={pages}
      onAttach={attach}
      onSave={async (body) => {
        await api("PATCH", `/page-comments/${comment.id}`, { body });
        await onChanged();
      }}
      onReact={(emoji, is_on) => attempt(() => api("POST", `/page-comments/${comment.id}/reactions`, { emoji, is_on }))}
      onDelete={() => attempt(() => api("DELETE", `/page-comments/${comment.id}`))}
    />
  );

  const thread = (comment: PageComment) => {
    const range = ranges.get(comment.id);
    return (
      <li key={comment.id} className="thread" data-thread={comment.id} tabIndex={-1}>
        {comment.quote &&
          (range ? (
            <button className="quoted" title="Show these words on the page" onClick={() => showWords(range)}>
              {comment.quote}
            </button>
          ) : (
            <p className="quoted muted">
              {comment.quote} <em>(the page no longer says this)</em>
            </p>
          ))}
        {view(comment)}
        <div className="replies">{comments.filter((reply) => reply.parent_id === comment.id).map(view)}</div>
        {canEdit &&
          (replyingTo === comment.id ? (
            <Form
              submit="Reply"
              onCancel={() => setReplyingTo(null)}
              onSubmit={async (data) => {
                await add(textFrom(data, "body"), { parent_id: comment.id });
                setReplyingTo(null);
              }}
            >
              <TextBox onAttach={attach} name="body" required rows={2} autoFocus aria-label="Reply" />
            </Form>
          ) : (
            <div className="buttons">
              <button onClick={() => setReplyingTo(comment.id)}>Reply</button>
              <button onClick={() => attempt(() => api("PATCH", `/page-comments/${comment.id}`, { is_resolved: !comment.is_resolved }))}>
                {comment.is_resolved ? "Open again" : "Resolve"}
              </button>
            </div>
          ))}
      </li>
    );
  };

  return (
    <section className="page-comments" aria-label="Comments" ref={section}>
      {selected && !quoting && (
        <SelectionButton
          text={text}
          at={selected}
          onPress={() => {
            setQuoting(selected);
            setSelected(null);
          }}
        />
      )}
      <h3>Comments{open.length > 0 && ` (${open.length})`}</h3>
      <Problem message={problem} />
      {canEdit && open.length === 0 && <p className="muted">Write about the whole page here, or select some words above to comment on them.</p>}
      <ul>{open.map(thread)}</ul>
      {resolved.length > 0 && (
        <details>
          <summary>{count(resolved.length, "resolved comment")}</summary>
          <ul>{resolved.map(thread)}</ul>
        </details>
      )}
      {canEdit && (
        <Form submit="Comment" clearAfter onSubmit={(data) => add(textFrom(data, "body"), {})}>
          <TextBox onAttach={attach} name="body" required rows={3} aria-label="New comment" placeholder="Write a comment. Type @ to mention someone." />
        </Form>
      )}
      {quoting && (
        <Dialog title="Comment on these words" onClose={() => setQuoting(null)}>
          <p className="quoted">{quoting.quote}</p>
          <Form
            submit="Comment"
            onCancel={() => setQuoting(null)}
            onSubmit={async (data) => {
              await add(textFrom(data, "body"), { quote: quoting.quote, place: quoting.place });
              setQuoting(null);
            }}
          >
            <TextBox onAttach={attach} name="body" required rows={3} autoFocus aria-label="Comment on these words" />
          </Form>
        </Dialog>
      )}
    </section>
  );
}

/** Floats beneath the words that are selected. */
function SelectionButton({ text, at, onPress }: { text: RefObject<HTMLDivElement | null>; at: { top: number; left: number }; onPress: () => void }) {
  const frame = text.current!;
  return (
    <button
      className="primary selection-button"
      style={{ top: frame.offsetTop + at.top, left: frame.offsetLeft + at.left }}
      // Pressing a button would otherwise take the selection away first.
      onPointerDown={(event) => event.preventDefault()}
      onMouseDown={(event) => event.preventDefault()}
      onClick={onPress}
    >
      Comment
    </button>
  );
}
