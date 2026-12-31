// What the editor's buttons do to Markdown text. Each function works out one change; `makeEdit` types it in.

/** Text to put in place of what is between two points, and what to leave selected afterwards. */
export interface Edit {
  start: number;
  end: number;
  text: string;
  selectStart: number;
  selectEnd: number;
}

/** The mark at the start of a heading, quote or list item. */
const LINE_MARK = /^(\s*)(#{1,6} +|> ?|[-*+] +\[[ xX]\] +|[-*+] +|\d+[.)] +)?/;

const LINE_KINDS = {
  heading: { matches: /^# /, mark: () => "# " },
  subheading: { matches: /^## /, mark: () => "## " },
  quote: { matches: /^> ?/, mark: () => "> " },
  bullets: { matches: /^\s*[-*+] +(?!\[[ xX]\] )/, mark: () => "- " },
  numbers: { matches: /^\s*\d+[.)] +/, mark: (index: number) => `${index + 1}. ` },
  checklist: { matches: /^\s*[-*+] +\[[ xX]\] +/, mark: () => "- [ ] " },
};
export type LineKind = keyof typeof LINE_KINDS;

/** Types a change into a text box, in a way that Ctrl+Z can take back. */
export function makeEdit(box: HTMLTextAreaElement, edit: Edit) {
  if (document.activeElement === box) {
    box.setSelectionRange(edit.start, edit.end);
    // Old, but still the only way for a page to change text without losing what can be undone.
    if (document.execCommand(edit.text ? "insertText" : "delete", false, edit.text)) {
      box.setSelectionRange(edit.selectStart, edit.selectEnd);
      return;
    }
  }
  box.setRangeText(edit.text, edit.start, edit.end);
  box.setSelectionRange(edit.selectStart, edit.selectEnd);
  // Lets whoever is listening for changes know, as if it had been typed.
  box.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Makes the selected words bold, italic or code, or takes that away if they already are. */
export function emphasise(text: string, start: number, end: number, mark: "**" | "*" | "`", example: string): Edit {
  const selected = text.slice(start, end);
  if (selected.trim() === "") {
    const at = start + mark.length;
    return { start, end: start, text: mark + example + mark, selectStart: at, selectEnd: at + example.length };
  }
  start += selected.length - selected.trimStart().length;
  end -= selected.length - selected.trimEnd().length;

  if (text.slice(start, end).includes("\n")) {
    // Marks can't stretch across paragraphs or list items, so each line gets its own.
    const lines = text.slice(start, end).split("\n").map((line) => {
      const before = LINE_MARK.exec(line)![0];
      return { before, words: line.slice(before.length) };
    });
    const isOn = lines.every(({ words }) => !words || marksAround(words, 0, words.length, mark).inside);
    const changed = lines
      .map(({ before, words }) => before + (!words ? "" : isOn ? words.slice(mark.length, -mark.length) : mark + words + mark))
      .join("\n");
    return { start, end, text: changed, selectStart: start, selectEnd: start + changed.length };
  }

  const { inside, outside } = marksAround(text, start, end, mark);
  if (inside || outside) {
    if (outside) [start, end] = [start - mark.length, end + mark.length];
    const words = text.slice(start + mark.length, end - mark.length);
    return { start, end, text: words, selectStart: start, selectEnd: start + words.length };
  }
  const words = text.slice(start, end);
  return { start, end, text: mark + words + mark, selectStart: start + mark.length, selectEnd: start + mark.length + words.length };
}

/** Whether a mark is just inside both ends of a selection, or just outside them. */
function marksAround(text: string, start: number, end: number, mark: string) {
  const sign = mark[0]!;
  const words = text.slice(start, end);
  const count = (from: string, atEnd: boolean) => {
    let length = 0;
    while (from.at(atEnd ? -1 - length : length) === sign && length < from.length) length++;
    return length;
  };
  // Three stars are bold and italic together.
  const has = (signs: number) => (mark === "*" ? signs === 1 || signs === 3 : signs >= mark.length);
  return {
    inside: words.length > 2 * mark.length && has(Math.min(count(words, false), count(words, true))),
    outside: has(Math.min(count(text.slice(0, start), true), count(text.slice(end), false))),
  };
}

/** Turns the selected lines into a heading, quote or list, or back into plain text if they already are. */
export function changeLines(text: string, start: number, end: number, kind: LineKind): Edit {
  const isCursor = start === end;
  // A selection that stops at the start of a line doesn't include that line.
  if (!isCursor && text[end - 1] === "\n") end--;
  const from = text.lastIndexOf("\n", start - 1) + 1;
  const to = text.indexOf("\n", end) === -1 ? text.length : text.indexOf("\n", end);
  const lines = text.slice(from, to).split("\n");
  const { matches, mark } = LINE_KINDS[kind];
  const isBlank = lines.every((line) => line.trim() === "");
  const isOn = !isBlank && lines.every((line) => line.trim() === "" || matches.test(line));

  let index = 0;
  const changed = lines.map((line) => {
    if (line.trim() === "" && !isBlank) return line;
    const [old, indent] = LINE_MARK.exec(line)!;
    if (kind === "quote") return isOn ? line.replace(matches, "") : mark(index) + line;
    const kept = kind === "heading" || kind === "subheading" ? "" : indent;
    return kept + (isOn ? "" : mark(index++)) + line.slice(old.length);
  });

  // Without a blank line between them, Markdown runs a list or quote together with the text around it.
  const isApart = kind === "heading" || kind === "subheading" || isOn;
  const touches = (line: string) => !isApart && line.trim() !== "" && !matches.test(line);
  const before = from > 0 && touches(text.slice(text.lastIndexOf("\n", from - 2) + 1, from - 1)) ? "\n" : "";
  const after = to < text.length && touches(text.slice(to + 1).split("\n", 1)[0]!) ? "\n" : "";

  const middle = changed.join("\n");
  const first = from + before.length;
  // Keeps the cursor beside the same letter.
  const cursor = first + Math.max(0, start - from + middle.length - (to - from));
  return {
    start: from,
    end: to,
    text: before + middle + after,
    selectStart: isCursor ? cursor : first,
    selectEnd: isCursor ? cursor : first + middle.length,
  };
}

/** Puts something on lines of its own, with a blank line either side. `select` is what to leave selected in it. */
export function insertBlock(text: string, start: number, end: number, block: string, select: string): Edit {
  const before = text.slice(0, start);
  const after = text.slice(end);
  const above = before === "" || before.endsWith("\n\n") ? "" : before.endsWith("\n") ? "\n" : "\n\n";
  const below = after.startsWith("\n\n") ? "" : after.startsWith("\n") ? "\n" : "\n\n";
  const selectStart = start + above.length + block.indexOf(select);
  return { start, end, text: above + block + below, selectStart, selectEnd: selectStart + select.length };
}

/** Code within a sentence, or a block of it for several lines. */
export function makeCode(text: string, start: number, end: number): Edit {
  const selected = text.slice(start, end);
  return selected.trim().includes("\n")
    ? insertBlock(text, start, end, `\`\`\`\n${selected.replace(/^\n+|\n+$/g, "")}\n\`\`\``, selected.trim())
    : emphasise(text, start, end, "`", "code");
}

export function makeLink(start: number, end: number, words: string, address: string): Edit {
  // An address without https:// would be taken for a page on this server.
  const whole = /^([a-z][a-z\d+.-]*:|\/)/i.test(address) ? address : `https://${address}`;
  // These would end the link early.
  const safe = whole.replace(/[\s<>()]/g, (sign) => `%${sign.charCodeAt(0).toString(16)}`);
  const link = `[${words.replace(/[[\]\\]/g, "\\$&")}](${safe})`;
  return { start, end, text: link, selectStart: start + link.length, selectEnd: start + link.length };
}

/** What Enter does part-way through a list or table: starts the next item or row, or ends it if this one is empty. */
export function continueLine(text: string, cursor: number): Edit | null {
  const from = text.lastIndexOf("\n", cursor - 1) + 1;
  const line = text.slice(from, cursor);
  const rest = text.slice(cursor).split("\n", 1)[0]!;
  const type = (added: string): Edit => ({ start: cursor, end: cursor, text: added, selectStart: cursor + added.length, selectEnd: cursor + added.length });
  const clear: Edit = { start: from, end: cursor, text: "", selectStart: from, selectEnd: from };

  const item = /^(\s*)(?:([-*+])|(\d+)([.)]))( +)(\[[ xX]\] +)?(.*)$/.exec(line);
  if (item) {
    const [, indent, bullet, number, dot, gap, tick, words] = item;
    if (!words && !rest) return clear;
    return words ? type(`\n${indent}${bullet ?? `${Number(number) + 1}${dot}`}${gap}${tick ? "[ ] " : ""}`) : null;
  }

  const above = text.slice(text.lastIndexOf("\n", from - 2) + 1, Math.max(0, from - 1));
  if (/^\|.*\|\s*$/.test(line) && !rest && above.startsWith("|")) {
    if (/^[|\s]*$/.test(line)) return clear;
    const cells = line.replace(/\\\||[^|]/g, "").length - 1;
    const row = type(`\n|${"  |".repeat(cells)}`);
    // Ready to type in the first cell.
    return { ...row, selectStart: cursor + 3, selectEnd: cursor + 3 };
  }
  return null;
}
