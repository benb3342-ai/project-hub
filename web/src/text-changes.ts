// Works out what changed between two versions of a page: first line by line, and then the words within each line.

export type Kind = "same" | "added" | "removed";

export interface Piece {
  kind: Kind;
  text: string;
}

/** One line of the comparison. A line that was reworded has pieces of every kind. */
export interface Row {
  kind: Kind | "reworded";
  pieces: Piece[];
}

/** Comparing takes this many steps at most, so that two huge pages can't freeze the browser. */
const MOST_STEPS = 4_000_000;

/** How much of two lines must be the same for one to be the other reworded, from 0 to 1. */
const ALIKE = 0.4;

/** Keeps as much as possible the same, in order, and says what was removed or added around it. */
function compare(before: string[], after: string[]): Piece[] {
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  let end = 0;
  while (end < before.length - start && end < after.length - start && before.at(-1 - end) === after.at(-1 - end)) end++;

  const as = (kind: Kind) => (text: string): Piece => ({ kind, text });
  const a = before.slice(start, before.length - end);
  const b = after.slice(start, after.length - end);
  return [...before.slice(0, start).map(as("same")), ...compareMiddle(a, b), ...before.slice(before.length - end).map(as("same"))];

  function compareMiddle(a: string[], b: string[]): Piece[] {
    if (a.length * b.length > MOST_STEPS) return [...a.map(as("removed")), ...b.map(as("added"))];
    // The most that can stay the same from each pair of places to the end.
    const width = b.length + 1;
    const most = new Uint32Array((a.length + 1) * width);
    for (let i = a.length - 1; i >= 0; i--) {
      for (let j = b.length - 1; j >= 0; j--) {
        most[i * width + j] = a[i] === b[j] ? most[(i + 1) * width + j + 1]! + 1 : Math.max(most[(i + 1) * width + j]!, most[i * width + j + 1]!);
      }
    }
    const pieces: Piece[] = [];
    let [i, j] = [0, 0];
    while (i < a.length && j < b.length) {
      if (a[i] === b[j]) {
        pieces.push({ kind: "same", text: a[i]! });
        i++;
        j++;
      } else if (most[(i + 1) * width + j]! >= most[i * width + j + 1]!) pieces.push({ kind: "removed", text: a[i++]! });
      else pieces.push({ kind: "added", text: b[j++]! });
    }
    return [...pieces, ...a.slice(i).map(as("removed")), ...b.slice(j).map(as("added"))];
  }
}

/** Compares two lines word by word. The answer is null if they have too little in common to be the same line. */
function reword(before: string, after: string): Piece[] | null {
  const words = (line: string) => line.split(/(\s+|[^\p{L}\p{N}\s])/u).filter(Boolean);
  const found = compare(words(before), words(after));
  const length = (text: string) => text.replace(/\s/g, "").length;
  const same = found.reduce((sum, piece) => sum + (piece.kind === "same" ? length(piece.text) : 0), 0);
  if (2 * same < ALIKE * (length(before) + length(after))) return null;

  // Joins words up, so that a phrase shows as one change rather than one for each word.
  const pieces: Piece[] = [];
  let [removed, added] = ["", ""];
  const finish = () => {
    if (removed) pieces.push({ kind: "removed", text: removed });
    if (added) pieces.push({ kind: "added", text: added });
    [removed, added] = ["", ""];
  };
  found.forEach(({ kind, text }, index) => {
    const next = found[index + 1];
    if (kind === "removed") removed += text;
    else if (kind === "added") added += text;
    else if ((removed || added) && !text.trim() && next && next.kind !== "same") {
      removed += text;
      added += text;
    } else {
      finish();
      const last = pieces.at(-1);
      if (last?.kind === "same") last.text += text;
      else pieces.push({ kind: "same", text });
    }
  });
  finish();
  return pieces;
}

/** Everything in both versions of a page, and what happened to it. Blank lines that came or went are left out. */
export function textChanges(before: string, after: string): Row[] {
  const rows: Row[] = [];
  let removed: string[] = [];
  let added: string[] = [];
  const whole = (kind: Kind, text: string) => rows.push({ kind, pieces: [{ kind, text }] });

  /** Pairs up the lines that were reworded, out of some that were removed and the ones in their place. */
  function finish() {
    const isLong = removed.length * added.length > 2000;
    /** New lines waiting for the old ones in the same place to go first. */
    let waiting: string[] = [];
    const show = (old: string[]) => {
      old.forEach((line) => whole("removed", line));
      waiting.forEach((line) => whole("added", line));
      waiting = [];
    };
    for (const line of added) {
      let pieces: Piece[] | null = null;
      const index = removed.findIndex((old, place) => (isLong && place > 0 ? false : (pieces = reword(old, line)) !== null));
      if (pieces && index >= 0) {
        show(removed.splice(0, index + 1).slice(0, -1));
        rows.push({ kind: "reworded", pieces });
      } else waiting.push(line);
    }
    show(removed);
    [removed, added] = [[], []];
  }

  for (const { kind, text } of compare(before.split("\n"), after.split("\n"))) {
    if (kind === "same") {
      finish();
      whole("same", text);
    } else if (text.trim()) (kind === "removed" ? removed : added).push(text);
  }
  finish();
  return rows;
}
