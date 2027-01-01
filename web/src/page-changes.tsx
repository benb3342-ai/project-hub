// Shows what changed between two versions of a wiki page.

import { useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { type Row, textChanges } from "./text-changes";
import { Dialog, Problem, formatTime } from "./ui";

export interface PageVersion {
  version: number;
  title: string;
  user_name: string;
  created_at: string;
}

interface WithText {
  title: string;
  body: string;
}

/** How many unchanged lines to show around each change. */
const AROUND = 2;

export function PageChanges({ pageId, versions, first, onClose }: { pageId: number; versions: PageVersion[]; first: [number, number]; onClose: () => void }) {
  const [from, setFrom] = useState(first[0]);
  const [to, setTo] = useState(first[1]);
  const [texts, setTexts] = useState<[WithText, WithText] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    setProblem(null);
    const read = (version: number) => api<WithText>("GET", `/pages/${pageId}/versions/${version}`);
    Promise.all([read(from), read(to)]).then(
      (both) => current && setTexts(both),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [pageId, from, to]);

  const choice = (label: string, value: number, onChange: (version: number) => void) => (
    <label>
      {label}{" "}
      <select value={value} onChange={(event) => onChange(Number(event.target.value))}>
        {versions.map((entry) => (
          <option key={entry.version} value={entry.version}>
            Version {entry.version}, {entry.user_name}, {formatTime(entry.created_at)}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <Dialog title="What changed" onClose={onClose}>
      <div className="settings-line">
        {choice("From", from, setFrom)}
        {choice("To", to, setTo)}
      </div>
      <Problem message={problem} />
      {texts && <Changes before={texts[0]} after={texts[1]} />}
      <div className="buttons">
        <button onClick={onClose}>Close</button>
      </div>
    </Dialog>
  );
}

function Changes({ before, after }: { before: WithText; after: WithText }) {
  const rows = textChanges(before.body, after.body);
  const isNear = (index: number) => rows.slice(Math.max(0, index - AROUND), index + AROUND + 1).some((row) => row.kind !== "same");
  const parts: (Row | number)[] = [];
  rows.forEach((row, index) => {
    const last = parts.at(-1);
    if (isNear(index)) parts.push(row);
    else if (typeof last === "number") parts[parts.length - 1] = last + 1;
    else parts.push(1);
  });
  const isSame = rows.every((row) => row.kind === "same");
  return (
    <>
      {before.title !== after.title && (
        <p className="new-title">
          The title was <del>{before.title}</del> and is now <ins>{after.title}</ins>.
        </p>
      )}
      {isSame ? (
        <p className="muted">The words on the page are the same in both.</p>
      ) : (
        <div className="page-changes" tabIndex={0} role="region" aria-label="Changes">
          {parts.map((part, index) =>
            typeof part === "number" ? (
              <p key={index} className="muted">
                {part === 1 ? "… 1 line the same" : `… ${part} lines the same`}
              </p>
            ) : (
              <div key={index} className={part.kind}>
                {part.pieces.map(({ kind, text }, place) =>
                  kind === "added" ? <ins key={place}>{text}</ins> : kind === "removed" ? <del key={place}>{text}</del> : text,
                )}
              </div>
            ),
          )}
        </div>
      )}
    </>
  );
}
