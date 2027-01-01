// The editor for wiki pages: buttons for formatting, and a preview that keeps up with the typing.

import { type KeyboardEvent, type MouseEvent, memo, useDeferredValue, useEffect, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";
import { type Edit, type LineKind, changeLines, continueLine, emphasise, insertBlock, makeCode, makeEdit, makeLink } from "./formatting";
import { Markdown, type PageSummary } from "./markdown";
import { TextBox } from "./text-box";
import { Dialog, Field, Form, textFrom } from "./ui";
import { WorkListForm } from "./work-list";

const TABLE = "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |";

const LINE_BUTTONS: { kind: LineKind; label: string }[] = [
  { kind: "heading", label: "Heading" },
  { kind: "subheading", label: "Subheading" },
  { kind: "bullets", label: "• List" },
  { kind: "numbers", label: "1. List" },
  { kind: "checklist", label: "☑ Checklist" },
  { kind: "quote", label: "Quote" },
];

/** Works out a change from the text and what is selected in it. */
type Change = (text: string, start: number, end: number) => Edit;

const bold: Change = (text, start, end) => emphasise(text, start, end, "**", "bold text");
const italic: Change = (text, start, end) => emphasise(text, start, end, "*", "italic text");

const PreviewText = memo(Markdown);

interface Props {
  text: string;
  pages: PageSummary[];
  onChange: (text: string) => void;
  /** Attaches a file to the page and returns its number. */
  onAttach: (file: File) => Promise<number>;
}

export function PageEditor({ text, pages, onChange, onAttach }: Props) {
  const area = useRef<HTMLDivElement>(null);
  const preview = useRef<HTMLElement>(null);
  /** The words to start a new link with, while its address is being asked for. */
  const [linkWords, setLinkWords] = useState<string | null>(null);
  const [isAddingWork, setAddingWork] = useState(false);
  // Only matters on narrow screens, which have no room for both.
  const [showing, setShowing] = useState<"write" | "preview">("write");
  // Lets typing carry on while a long page's preview catches up.
  const previewed = useDeferredValue(text);
  const box = () => area.current!.querySelector("textarea")!;

  function change(work: Change) {
    const element = box();
    element.focus();
    makeEdit(element, work(element.value, element.selectionStart, element.selectionEnd));
  }

  /** Keeps the preview level with the text, by how far through each is. */
  function follow() {
    const writing = box();
    const reading = preview.current!;
    const through = writing.scrollTop / Math.max(1, writing.scrollHeight - writing.clientHeight);
    reading.scrollTop = through * (reading.scrollHeight - reading.clientHeight);
  }
  useEffect(follow, [previewed]);

  function press(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.nativeEvent.isComposing || event.altKey) return;
    const withControl = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (withControl && !event.shiftKey && (key === "b" || key === "i")) {
      event.preventDefault();
      change(key === "b" ? bold : italic);
    } else if (event.key === "Enter" && !withControl && !event.shiftKey) {
      const { value, selectionStart, selectionEnd } = event.currentTarget;
      const next = selectionStart === selectionEnd ? continueLine(value, selectionStart) : null;
      if (!next) return;
      event.preventDefault();
      makeEdit(event.currentTarget, next);
    }
  }

  /** Opens links in a new tab, so that pressing one doesn't leave the page part-way through writing it. */
  function openElsewhere(event: MouseEvent) {
    const link = (event.target as Element).closest("a");
    if (!link) return;
    event.preventDefault();
    event.stopPropagation();
    window.open(link.href, "_blank", "noopener");
  }

  const button = (label: string, work: Change, hint?: string, className?: string) => (
    <button key={label} type="button" title={hint} aria-label={hint && label.length === 1 ? hint : undefined} className={className} onClick={() => change(work)}>
      {label}
    </button>
  );

  const toolbar = (
    <>
      {button("B", bold, "Bold (Ctrl+B)", "bold")}
      {button("I", italic, "Italic (Ctrl+I)", "italic")}
      {LINE_BUTTONS.map(({ kind, label }) => button(label, (value, start, end) => changeLines(value, start, end, kind)))}
      <button type="button" onClick={() => setLinkWords(box().value.slice(box().selectionStart, box().selectionEnd))}>
        Link
      </button>
      <select
        aria-label="Link to a page"
        value=""
        onChange={(event) => {
          const words = `[[${event.target.value}]]`;
          change((_, start, end) => ({ start, end, text: words, selectStart: start + words.length, selectEnd: start + words.length }));
        }}
      >
        <option value="">Link to a page</option>
        {pages.map((page) => (
          <option key={page.id}>{page.title}</option>
        ))}
      </select>
      {button("Table", (value, _, end) => insertBlock(value, end, end, TABLE, "Column 1"))}
      {button("Code", makeCode)}
      <button type="button" title="A list of work items that keeps itself up to date" onClick={() => setAddingWork(true)}>
        List of work
      </button>
    </>
  );

  return (
    <div className="page-editor" ref={area} data-showing={showing}>
      <div className="segments" role="group" aria-label="Show">
        <button type="button" aria-pressed={showing === "write"} onClick={() => setShowing("write")}>
          Write
        </button>
        <button type="button" aria-pressed={showing === "preview"} onClick={() => setShowing("preview")}>
          Preview
        </button>
      </div>
      <TextBox
        toolbar={toolbar}
        takesAnyFile
        onAttach={onAttach}
        name="body"
        aria-label="Page text"
        placeholder="Write here. Type @ to mention someone."
        autoFocus
        value={text}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={press}
        onScroll={follow}
      />
      <section className="page-preview" aria-label="Preview" ref={preview} tabIndex={0} onClickCapture={openElsewhere}>
        {previewed.trim() ? <PreviewText text={previewed} pages={pages} isPage /> : <p className="muted">What you write shows here as it will look.</p>}
      </section>
      {isAddingWork &&
        createPortal(
          <div onSubmit={(event) => event.stopPropagation()}>
            <WorkListForm
              onClose={() => setAddingWork(false)}
              onAdd={(block) => {
                flushSync(() => setAddingWork(false));
                change((value, _, end) => insertBlock(value, end, end, block, "```work"));
              }}
            />
          </div>,
          document.body,
        )}
      {linkWords !== null &&
        // Kept outside the page's own form, because forms can't go inside each other.
        createPortal(
          <div onSubmit={(event) => event.stopPropagation()}>
            <Dialog title="Add a link" onClose={() => setLinkWords(null)}>
              <Form
                submit="Add link"
                onCancel={() => setLinkWords(null)}
                onSubmit={async (data) => {
                  const address = textFrom(data, "address").trim();
                  // The text box can't be typed in until the dialog has gone.
                  flushSync(() => setLinkWords(null));
                  change((_, start, end) => makeLink(start, end, textFrom(data, "words").trim() || address, address));
                }}
              >
                <Field label="Address">
                  <input name="address" required autoFocus placeholder="https://" />
                </Field>
                <Field label="Words to show" hint="Leave empty to show the address.">
                  <input name="words" defaultValue={linkWords} />
                </Field>
              </Form>
            </Dialog>
          </div>,
          document.body,
        )}
    </div>
  );
}
