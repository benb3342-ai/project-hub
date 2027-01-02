// Moves cards with a finger or the keyboard.
//
// Browsers only send drag and drop events for a mouse, or do so differently on each device. This sends the same
// events for the other two, so a screen that works with a mouse needs to do nothing more.

import { useSyncExternalStore } from "react";

/** How long to hold a finger still before a card is picked up. Anything quicker is a tap, or scrolling. */
const HOLD = 300;
/** How far a finger can slip in that time, and how close to an edge makes the page scroll. In pixels. */
const SLIP = 10;
const EDGE = 48;

const CARD = '[draggable="true"]';
const LIST = "[data-drop]";
const CONTROLS = "button, input, select, textarea, summary, label";

/** What to tell people while they move a card with the keyboard, and where it ended up. */
let words = "";
const listeners = new Set<() => void>();

function say(text: string) {
  words = text;
  listeners.forEach((listener) => listener());
}

export const useMovingWords = () =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => words,
  );

/** Sends one drag and drop event, and says whether anything accepted it. */
function send(type: string, target: Element, data: DataTransfer, at: { x: number; y: number }, relatedTarget: Element | null = null): boolean {
  const options = { bubbles: true, cancelable: true, clientX: at.x, clientY: at.y, dataTransfer: data, relatedTarget };
  return !target.dispatchEvent(new DragEvent(type, options));
}

// With a finger

interface Touching {
  card: HTMLElement;
  start: { x: number; y: number };
  at: { x: number; y: number };
  timer: number;
  /** The rest is only there once the card has been picked up. */
  data?: DataTransfer;
  picture?: HTMLElement;
  over?: Element | null;
  isWelcome?: boolean;
}

let touching: Touching | null = null;

function pickUp() {
  const held = touching!;
  const box = held.card.getBoundingClientRect();
  held.data = new DataTransfer();
  held.picture = held.card.cloneNode(true) as HTMLElement;
  held.picture.removeAttribute("data-item");
  held.picture.setAttribute("aria-hidden", "true");
  held.picture.classList.add("in-hand");
  Object.assign(held.picture.style, { width: `${box.width}px`, left: `${box.left}px`, top: `${box.top}px` });
  document.body.append(held.picture);
  // Snapping to a column would undo the scrolling below.
  document.documentElement.classList.add("carrying");
  send("dragstart", held.card, held.data, held.at);
  navigator.vibrate?.(10);
  follow();
  requestAnimationFrame(scrollAtEdges);
}

/** Moves the card's picture with the finger, and tells whatever is under it. */
function follow() {
  const held = touching!;
  held.picture!.style.translate = `${held.at.x - held.start.x}px ${held.at.y - held.start.y}px`;
  const over = document.elementFromPoint(held.at.x, held.at.y);
  if (held.over && held.over !== over) send("dragleave", held.over, held.data!, held.at, over);
  held.over = over;
  held.isWelcome = over !== null && send("dragover", over, held.data!, held.at);
}

function scrollAtEdges() {
  const held = touching;
  if (!held?.picture) return;
  let hasScrolled = false;
  for (let box = held.over; box; box = box.parentElement) {
    const { left, right, top, bottom } = box.getBoundingClientRect();
    const near = (at: number, start: number, end: number) => (at < start + EDGE ? -8 : at > end - EDGE ? 8 : 0);
    const style = getComputedStyle(box);
    const canScroll = (overflow: string) => overflow === "auto" || overflow === "scroll";
    const before = [box.scrollLeft, box.scrollTop];
    if (canScroll(style.overflowX)) box.scrollLeft += near(held.at.x, Math.max(left, 0), Math.min(right, window.innerWidth));
    if (canScroll(style.overflowY)) box.scrollTop += near(held.at.y, Math.max(top, 0), Math.min(bottom, window.innerHeight));
    hasScrolled ||= box.scrollLeft !== before[0] || box.scrollTop !== before[1];
  }
  if (hasScrolled) follow();
  requestAnimationFrame(scrollAtEdges);
}

function letGo(isDropped: boolean) {
  const held = touching;
  if (!held) return;
  clearTimeout(held.timer);
  touching = null;
  held.card.draggable = true;
  if (!held.picture) return;
  held.picture.remove();
  document.documentElement.classList.remove("carrying");
  if (held.over) {
    if (isDropped && held.isWelcome) send("drop", held.over, held.data!, held.at);
    else send("dragleave", held.over, held.data!, held.at);
  }
  send("dragend", held.card, held.data!, held.at);
}

function onTouchStart(event: TouchEvent) {
  letGo(false);
  const target = event.target as Element;
  const card = target.closest<HTMLElement>(CARD);
  if (!card || event.touches.length !== 1 || target.closest(CONTROLS)) return;
  const at = { x: event.touches[0]!.clientX, y: event.touches[0]!.clientY };
  touching = { card, start: at, at, timer: window.setTimeout(pickUp, HOLD) };
  // Some devices start a drag of their own after a long press.
  card.draggable = false;
}

function onTouchMove(event: TouchEvent) {
  if (!touching) return;
  touching.at = { x: event.touches[0]!.clientX, y: event.touches[0]!.clientY };
  if (touching.picture) {
    // Otherwise the page would scroll as well.
    event.preventDefault();
    follow();
  } else if (Math.hypot(touching.at.x - touching.start.x, touching.at.y - touching.start.y) > SLIP) {
    letGo(false);
  }
}

function onTouchEnd(event: TouchEvent) {
  // Otherwise letting go would also open the card.
  if (touching?.picture) event.preventDefault();
  letGo(true);
}

// With the keyboard

interface Place {
  list: HTMLElement;
  /** Which card it goes in front of, counting from nought. The number of cards means the end. */
  index: number;
}

interface Holding {
  id: string;
  card: HTMLElement;
  data: DataTransfer;
  name: string;
  from: Place;
  place: Place;
  /** Whether the card can be put down there. */
  isWelcome: boolean;
}

let holding: Holding | null = null;

const MIDDLE = { x: 0, y: 0 };
const lists = () => [...document.querySelectorAll<HTMLElement>(LIST)].filter((list) => list.offsetParent !== null);
/** The cards in a list, without the one being moved. */
const cardsIn = (list: HTMLElement) => [...list.querySelectorAll<HTMLElement>("[data-item]")].filter((card) => card !== holding?.card);

/** The next list in some direction that lines up with this one. */
function nextList(from: HTMLElement, key: string, isGood: (list: HTMLElement) => boolean): HTMLElement | undefined {
  const box = from.getBoundingClientRect();
  const isAcross = key === "ArrowLeft" || key === "ArrowRight";
  const isForward = key === "ArrowRight" || key === "ArrowDown";
  const [start, end, otherStart, otherEnd] = isAcross ? (["left", "right", "top", "bottom"] as const) : (["top", "bottom", "left", "right"] as const);
  const gapTo = (list: HTMLElement) => {
    const other = list.getBoundingClientRect();
    return isForward ? other[start] - box[end] : box[start] - other[end];
  };
  return lists()
    .filter((list) => {
      const other = list.getBoundingClientRect();
      return list !== from && isGood(list) && gapTo(list) >= -1 && other[otherStart] < box[otherEnd] && other[otherEnd] > box[otherStart];
    })
    .sort((a, b) => gapTo(a) - gapTo(b))[0];
}

/** Where an arrow key leads from a place, or nothing if there is nowhere to go. */
function step({ list, index }: Place, key: string): Place | null {
  // A card that is being moved can go at the end, and into an empty list.
  const last = (other: HTMLElement) => cardsIn(other).length - (holding ? 0 : 1);
  if (key === "ArrowUp" && index > 0) return { list, index: index - 1 };
  if (key === "ArrowDown" && index < last(list)) return { list, index: index + 1 };
  const next = nextList(list, key, (other) => last(other) >= 0);
  if (!next) return null;
  return { list: next, index: key === "ArrowUp" ? last(next) : key === "ArrowDown" ? 0 : Math.min(index, last(next)) };
}

/** The element to send events to for a place, and where on it. */
function spotFor({ list, index }: Place): [Element, { x: number; y: number }] {
  const card = cardsIn(list)[index];
  if (!card) return [list, MIDDLE];
  const box = card.getBoundingClientRect();
  return [card, { x: box.left + 1, y: box.top + 1 }];
}

function describe({ list, index }: Place): string {
  const row = list.closest("section[aria-label]")?.getAttribute("aria-label");
  const name = list.getAttribute("aria-label") ?? list.querySelector("ul[aria-label]")?.getAttribute("aria-label");
  return `${[row !== name && row, name].filter(Boolean).join(", ")}, ${index + 1} of ${cardsIn(list).length + 1}`;
}

function show(place: Place) {
  const { data, name } = holding!;
  if (holding!.place.list !== place.list) send("dragleave", holding!.place.list, data, MIDDLE, place.list);
  holding!.place = place;
  const [target, at] = spotFor(place);
  holding!.isWelcome = send("dragover", target, data, at);
  target.scrollIntoView({ block: "nearest", inline: "nearest" });
  const where = holding!.isWelcome ? describe(place) : `${describe(place)}, but it can't go here`;
  say(`Moving ${name}. ${where}. Arrow keys move it, Space puts it down, Escape leaves it where it was.`);
}

function putDown(isDropped: boolean) {
  const { id, card, data, name, from, place, isWelcome } = holding!;
  const [target, at] = spotFor(place);
  const isMoved = isDropped && isWelcome && (place.list !== from.list || place.index !== from.index);
  const where = describe(place);
  if (isMoved) send("drop", target, data, at);
  else send("dragleave", place.list, data, MIDDLE);
  if (card.isConnected) send("dragend", card, data, MIDDLE);
  holding = null;
  say(isMoved ? `Moved ${name} to ${where}.` : `Left ${name} where it was.`);
  if (isMoved) keepFocusOn(id);
}

/** A card that moves to another list is drawn again, so it loses the focus. */
function keepFocusOn(id: string) {
  const until = Date.now() + 1500;
  const check = () => {
    if (document.activeElement === document.body) focusOn(document.querySelector(`${LIST} [data-item="${id}"]`));
    if (Date.now() < until && !holding) setTimeout(check, 50);
  };
  check();
}

function focusOn(card: HTMLElement | null | undefined) {
  (card?.matches("[tabindex]") ? card : card?.querySelector<HTMLElement>("a"))?.focus();
}

function onKeyDown(event: KeyboardEvent) {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return;
  const isArrow = event.key.startsWith("Arrow");
  if (holding) {
    if (!holding.card.isConnected || event.key === "Escape" || event.key === "Tab") putDown(false);
    else if (event.key === " " || event.key === "Enter") putDown(true);
    else if (isArrow) {
      const next = step(holding.place, event.key);
      if (next) show(next);
    }
    // Nothing else should happen until the card has been put down.
    event.preventDefault();
    event.stopImmediatePropagation();
    return;
  }
  if (!isArrow && event.key !== " ") return;
  const focused = document.activeElement;
  const card = focused?.closest<HTMLElement>("[data-item]");
  const list = card?.closest<HTMLElement>(LIST);
  // Only the card itself, not a button or a box inside it, or a link in one of a dashboard's panels.
  if (!card?.matches("li") || !list || (focused !== card && !focused!.matches("a"))) return;
  const place = { list, index: cardsIn(list).indexOf(card) };
  if (isArrow) {
    const next = step(place, event.key);
    if (next) focusOn(cardsIn(next.list)[next.index]);
  } else {
    if (!card.matches(CARD)) return;
    const data = new DataTransfer();
    send("dragstart", card, data, MIDDLE);
    holding = { id: card.dataset.item!, card, data, name: data.getData("text/plain"), from: place, place, isWelcome: true };
    show(place);
  }
  event.preventDefault();
  event.stopImmediatePropagation();
}

document.addEventListener("touchstart", onTouchStart, { passive: true });
document.addEventListener("touchmove", onTouchMove, { passive: false });
document.addEventListener("touchend", onTouchEnd, { passive: false });
document.addEventListener("touchcancel", () => letGo(false));
// A long press would otherwise open the browser's menu for the card's link.
document.addEventListener("contextmenu", (event) => touching && event.preventDefault());
window.addEventListener("keydown", onKeyDown, { capture: true });
// Clicking somewhere else leaves the card where it was.
window.addEventListener("pointerdown", () => holding && putDown(false), { capture: true });
