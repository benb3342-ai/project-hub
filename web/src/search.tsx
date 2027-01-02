// One search across the work items, wiki pages and comments in every project, and the things people can do.

import { type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { api, messageOf } from "./api";
import { type Command, Keys, open } from "./commands";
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
  /** Where it goes, or what it does. */
  href?: string;
  run?: () => void;
  keys?: string;
  icon: ReactNode;
  itemKey?: string;
  title: string;
  /** Where it is, and anything else that helps tell it from others. */
  note: string;
  text: string;
}

const shortcut = /Mac|iP(hone|ad)/.test(navigator.platform) ? "⌘ K" : "Ctrl K";

/** Ctrl+K does the same from anywhere. */
export function SearchButton() {
  return (
    <button className="search-button" onClick={() => open("menu")}>
      Search <kbd>{shortcut}</kbd>
    </button>
  );
}

/** The commands that fit what someone has typed, or the most useful ones before they type anything. */
function commandsFor(commands: Command[], typed: string): { title: string; results: Result[] }[] {
  const words = typed.toLowerCase().split(/\s+/);
  const fitting = typed
    ? commands.filter(({ name }) => words.every((word) => ` ${name.toLowerCase()}`.includes(` ${word}`))).slice(0, 8)
    : commands.filter(({ isQuiet }) => !isQuiet);
  return [...new Set(fitting.map(({ group }) => group))].map((group) => ({
    title: group,
    results: fitting
      .filter((command) => command.group === group)
      .map(({ name, keys, run }) => ({ id: `command-${group}-${name}`.replace(/\W+/g, "-"), run, keys, icon: null, title: name, note: "", text: "" })),
  }));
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

export function SearchDialog({ commands, onClose }: { commands: Command[]; onClose: () => void }) {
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

  const groups = [...commandsFor(commands, typed), ...(answer ? groupsOf(answer.found) : [])];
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
      choose(active);
    }
  }

  function choose(result: Result) {
    onClose();
    if (result.href) navigate(result.href);
    // Once this has closed, so that it doesn't take the focus back from whatever opens.
    else setTimeout(() => result.run?.());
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
        placeholder="Find anything, or type what you want to do"
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          setChosen(0);
        }}
        onKeyDown={onKeyDown}
      />
      <Problem message={problem} />
      {answer && results.length === 0 && <p className="muted">Nothing matches. Try fewer words, or part of one.</p>}
      <div id="search-results" role="listbox" aria-label="Results" ref={list}>
        {groups.map((group) => (
          <div key={group.title} role="group" aria-label={group.title}>
            <h3>{group.title}</h3>
            {group.results.map((result) => {
              const props = {
                id: `found-${result.id}`,
                className: "result",
                role: "option",
                "aria-selected": result === active,
                tabIndex: -1,
              };
              if (!result.href) {
                return (
                  <div key={result.id} {...props} onClick={() => choose(result)}>
                    <span className="result-top">
                      <span className="title">{result.title}</span>
                      {result.keys && <span className="result-keys"><Keys keys={result.keys} /></span>}
                    </span>
                  </div>
                );
              }
              return (
                <Link key={result.id} {...props} href={result.href} onClick={onClose}>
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
              );
            })}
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
