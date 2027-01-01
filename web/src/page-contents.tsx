// The contents list of a long wiki page, made from its headings.

import { type RefObject, useEffect, useState } from "react";

/** Shorter pages don't need a list. */
const FEWEST = 3;

interface Heading {
  id: string;
  text: string;
  level: number;
}

/** The address of a heading: its words, and a number if the page has those words as a heading already. */
function addressOf(text: string, taken: Set<string>): string {
  const words = `section-${text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "")}`;
  let id = words;
  for (let count = 2; taken.has(id); count++) id = `${words}-${count}`;
  taken.add(id);
  return id;
}

/** `text` holds the page as it is shown, and `body` is what someone wrote. */
export function PageContents({ text, body }: { text: RefObject<HTMLElement | null>; body: string }) {
  const [headings, setHeadings] = useState<Heading[]>([]);
  const isWide = window.matchMedia("(min-width: 1520px)").matches;

  useEffect(() => {
    const taken = new Set<string>();
    const found = [...text.current!.querySelectorAll<HTMLElement>(":is(h1, h2, h3, h4)")].map((heading) => {
      const words = heading.textContent.trim();
      heading.id = addressOf(words, taken);
      return { id: heading.id, text: words, level: Number(heading.tagName[1]) };
    });
    setHeadings(found.filter((heading) => heading.text));
  }, [text, body]);

  // The browser looks for the heading in an address before the page has loaded, so look again.
  useEffect(() => {
    const id = window.location.hash.slice(1);
    const heading = headings.find((entry) => entry.id === id || encodeURIComponent(entry.id) === id);
    if (heading) document.getElementById(heading.id)?.scrollIntoView();
  }, [headings]);

  if (headings.length < FEWEST) return null;
  const top = Math.min(...headings.map((heading) => heading.level));
  return (
    <div className="contents">
      <details open={isWide}>
        <summary>Contents</summary>
        <ul aria-label="Contents">
          {headings.map((heading) => (
            <li key={heading.id} style={{ paddingLeft: (heading.level - top) * 12 }}>
              <a href={`#${heading.id}`}>{heading.text}</a>
            </li>
          ))}
        </ul>
      </details>
    </div>
  );
}
