// One search across the work items, wiki pages and comments in every project.

import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { api, messageOf } from "./api";
import { Link, navigate } from "./router";
import { TypeIcon, type TypeLook } from "./type-icons";
import { Dialog, Problem, addressOf, formatTime } from "./ui";

interface Found {
  items: (TypeLook & { key: string; title: string; text: string; state_name: string; project_name: string })[];
  pages: { id: number; title: string; text: string; project_key: string; project_name: string }[];
  comments: (TypeLook & { id: number; text: string; created_at: string; user_name: string; key: string; title: string; project_name: string })[];
  page_comments: { id: number; text: string; created_at: string; user_name: string; title: string; page_id: number; project_key: string; project_name: string }[];
  /** Whether there was more of anything than is shown. */
  has_more: boolean;
}

interface Result {
  id: string;
  href: string;
  icon: ReactNode;
  itemKey?: string;
  title: string;
  /** Where it is, and anything else that helps tell it from others. */
  note: string;
  text: string;
}

const shortcut = /Mac|iP(hone|ad)/.test(navigator.platform) ? "⌘ K" : "Ctrl K";

/** The sidebar's search button. Ctrl+K opens it from anywhere. */
export function SearchButton() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (event: globalThis.KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (!document.querySelector("dialog[open]")) setOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <>
      <button className="search-button" onClick={() => setOpen(true)}>
        Search <kbd>{shortcut}</kbd>
      </button>
      {open && <SearchDialog onClose={() => setOpen(false)} />}
    </>
  );
}

function groupsOf(found: Found): { title: string; results: Result[] }[] {
  return [
    {
      title: "Work items",
      results: found.items.map((item) => ({
        id: `item-${item.key}`,
        href: addressOf(item.key),
        icon: <TypeIcon {...item} />,
        itemKey: item.key,
        title: item.title,
        note: `${item.project_name} · ${item.state_name}`,
        text: item.text,
      })),
    },
    {
      title: "Wiki pages",
      results: found.pages.map((page) => ({
        id: `page-${page.id}`,
        href: `/p/${page.project_key}/wiki/${page.id}`,
        icon: null,
        title: page.title,
        note: page.project_name,
        text: page.text,
      })),
    },
    {
      title: "Comments",
      results: found.comments.map((comment) => ({
        id: `comment-${comment.id}`,
        href: addressOf(comment.key),
        icon: <TypeIcon {...comment} />,
        itemKey: comment.key,
        title: comment.title,
        note: `${comment.user_name}, ${formatTime(comment.created_at)} · ${comment.project_name}`,
        text: comment.text,
      })),
    },
    {
      title: "Comments on wiki pages",
      results: found.page_comments.map((comment) => ({
        id: `page-comment-${comment.id}`,
        href: `/p/${comment.project_key}/wiki/${comment.page_id}`,
        icon: null,
        title: comment.title,
        note: `${comment.user_name}, ${formatTime(comment.created_at)} · ${comment.project_name}`,
        text: comment.text,
      })),
    },
  ].filter((group) => group.results.length > 0);
}

function SearchDialog({ onClose }: { onClose: () => void }) {
  const [text, setText] = useState("");
  /** The latest answer, with the words it was for. */
  const [answer, setAnswer] = useState<{ found: Found; words: string[] } | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [chosen, setChosen] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const typed = text.trim();

  useEffect(() => {
    if (typed.length < 2) {
      setAnswer(null);
      return;
    }
    let current = true;
    const timer = setTimeout(async () => {
      try {
        const found = await api<Found>("GET", `/search?q=${encodeURIComponent(typed)}`);
        if (!current) return;
        setAnswer({ found, words: typed.split(/\s+/) });
        setChosen(0);
        setProblem(null);
      } catch (cause) {
        if (current) setProblem(messageOf(cause));
      }
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [typed]);

  const groups = answer ? groupsOf(answer.found) : [];
  const results = groups.flatMap((group) => group.results);
  const active = results[chosen];
  useEffect(() => void list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }), [chosen]);

  function onKeyDown(event: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step && results.length > 0) {
      event.preventDefault();
      setChosen((chosen + step + results.length) % results.length);
    } else if (event.key === "Enter" && active) {
      event.preventDefault();
      onClose();
      navigate(active.href);
    }
  }

  return (
    <Dialog title="Search everything" className="search-dialog" onClose={onClose}>
      <input
        type="search"
        autoFocus
        role="combobox"
        aria-expanded={results.length > 0}
        aria-controls="search-results"
        aria-activedescendant={active && `found-${active.id}`}
        aria-label="Search every project"
        placeholder="Work items, wiki pages and comments in every project"
        value={text}
        onChange={(event) => setText(event.target.value)}
        onKeyDown={onKeyDown}
      />
      <Problem message={problem} />
      {answer && results.length === 0 && <p className="muted">Nothing matches. Try fewer words, or part of one.</p>}
      <div id="search-results" role="listbox" aria-label="Results" ref={list}>
        {groups.map((group) => (
          <div key={group.title} role="group" aria-label={group.title}>
            <h3>{group.title}</h3>
            {group.results.map((result) => (
              <Link
                key={result.id}
                id={`found-${result.id}`}
                className="result"
                role="option"
                aria-selected={result === active}
                tabIndex={-1}
                href={result.href}
                onClick={onClose}
              >
                <span className="result-top">
                  {result.icon}
                  {result.itemKey && <span className="key">{result.itemKey}</span>}
                  <span className="title">
                    <Marked text={result.title} words={answer!.words} />
                  </span>
                  <span className="muted note-text">{result.note}</span>
                </span>
                {result.text && (
                  <span className="muted excerpt">
                    <Marked text={withoutFormatting(result.text)} words={answer!.words} />
                  </span>
                )}
              </Link>
            ))}
          </div>
        ))}
      </div>
      {answer?.found.has_more && <p className="muted">There is more. Add another word to narrow it down.</p>}
    </Dialog>
  );
}

/** Leaves out the most common Markdown signs, which only get in the way of a short extract. */
const withoutFormatting = (text: string) =>
  text
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "[picture]")
    .replace(/(^|\s)#{1,6} /g, "$1")
    .replace(/\*\*|`/g, "");

/** Text with the words that were searched for picked out. */
function Marked({ text, words }: { text: string; words: string[] }) {
  const pattern = words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|");
  // Splitting on a group keeps what matched, as every second part.
  return text.split(new RegExp(`(${pattern})`, "gi")).map((part, index) => (index % 2 === 1 ? <mark key={index}>{part}</mark> : part));
}
