// Finding words on a page again, so that a comment about them can point to them.
//
// A comment keeps the words it is about, and how many times the page says them before that.
// Nothing is added to the page's text, so editing a page never has to look after its comments.

/** Words on a page. */
export interface Quote {
  quote: string;
  place: number;
}

/** A page's words as one long text, with where each piece of it is on the page. */
interface PageText {
  text: string;
  pieces: { node: Text; start: number }[];
}

const BLOCKS = "p, li, h1, h2, h3, h4, h5, h6, td, th, pre, blockquote";

function read(root: Element): PageText {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, (node) =>
    // Live lists of work change by themselves, so they aren't part of what the page says.
    node instanceof Element && node.matches(".work-list") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
  );
  const pieces: PageText["pieces"] = [];
  let text = "";
  let block: Element | null = null;
  while (walker.nextNode()) {
    const node = walker.currentNode;
    if (node instanceof Element) {
      if (node.tagName === "BR") text += "\n";
      continue;
    }
    const holder = node.parentElement!.closest(BLOCKS);
    // Only space between paragraphs.
    if (!holder || !root.contains(holder)) continue;
    if (block && holder !== block) text += "\n";
    block = holder;
    pieces.push({ node: node as Text, start: text.length });
    text += (node as Text).data;
  }
  return { text, pieces };
}

/** Where a point on the page comes in its text. */
function offsetOf({ text, pieces }: PageText, container: Node, offset: number): number {
  const inText = pieces.find((piece) => piece.node === container);
  if (inText) return inText.start + offset;
  // The point is between elements, so use the first words after it.
  const point = document.createRange();
  point.setStart(container, offset);
  const next = pieces.find((piece) => point.comparePoint(piece.node, 0) >= 0);
  return next ? next.start : text.length;
}

/** What is selected on a page, if anything is. */
export function selectedQuote(root: Element): (Quote & { range: Range }) | null {
  const selection = window.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null;
  const range = selection.getRangeAt(0);
  if (!root.contains(range.commonAncestorContainer)) return null;
  const page = read(root);
  let start = offsetOf(page, range.startContainer, range.startOffset);
  const chosen = page.text.slice(start, offsetOf(page, range.endContainer, range.endOffset));
  const quote = chosen.trim();
  if (!quote) return null;
  start += chosen.indexOf(quote);
  let place = 0;
  for (let found = page.text.indexOf(quote); found >= 0 && found < start; found = page.text.indexOf(quote, found + 1)) place += 1;
  return { quote, place, range };
}

/** Finds each quote on a page. The answer is null for any that the page no longer says. */
export function findQuotes(root: Element, quotes: Quote[]): (Range | null)[] {
  const page = read(root);
  return quotes.map(({ quote, place }) => {
    let start = -1;
    for (let count = 0; count <= place; count += 1) {
      const next = page.text.indexOf(quote, start + 1);
      // There are fewer than there were, so the last of them is the best guess.
      if (next < 0) break;
      start = next;
    }
    if (start < 0) return null;
    const end = start + quote.length;
    const first = page.pieces.findLast((piece) => piece.start <= start)!;
    const last = page.pieces.findLast((piece) => piece.start < end)!;
    const range = document.createRange();
    range.setStart(first.node, Math.min(start - first.start, first.node.length));
    range.setEnd(last.node, Math.min(end - last.start, last.node.length));
    return range;
  });
}
