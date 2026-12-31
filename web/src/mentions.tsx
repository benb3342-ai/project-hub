// Mentioning people: a text box that suggests names after an @, and showing those names in text.

import { type KeyboardEvent, type SyntheticEvent, type TextareaHTMLAttributes, useId, useRef, useState } from "react";
import type { Member } from "./api";
import { useProject } from "./project";
import { Avatar } from "./ui";

/** Matches an @ and someone's full name, the same way the server does. The name is the first group. */
export function mentionPattern(members: Member[]): string {
  const names = members.map((member) => member.name.replace(/[.*+?^${}()|[\]\\/-]/g, "\\$&"));
  // Longest first, so that @Sam Smith isn't taken for @Sam.
  names.sort((one, other) => other.length - one.length);
  return `(?<![\\p{L}\\p{N}])@(?:${names.join("|")})(?![\\p{L}\\p{N}])`;
}

/** Plain text, with the people it mentions picked out. */
export function MentionText({ text }: { text: string }) {
  const { project } = useProject();
  if (project.members.length === 0) return <>{text}</>;
  // Splitting on a group keeps what matched, at every other place in the list.
  const parts = text.split(new RegExp(`(${mentionPattern(project.members)})`, "giu"));
  return (
    <>
      {parts.map((part, index) =>
        index % 2 ? (
          <span key={index} className="mention">
            {part}
          </span>
        ) : (
          part
        ),
      )}
    </>
  );
}

/** What is being typed after an @, and where to show suggestions for it. */
interface Typing {
  start: number;
  end: number;
  top: number;
  left: number;
  people: Member[];
}

const MOST_SUGGESTIONS = 6;

/** A text box where typing @ suggests people in the project. */
export function MentionBox({ onKeyDown, onBlur, ...props }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
  const { project } = useProject();
  const box = useRef<HTMLTextAreaElement>(null);
  const listId = useId();
  const [typing, setTyping] = useState<Typing | null>(null);
  const [chosen, setChosen] = useState(0);

  function look(event: SyntheticEvent<HTMLTextAreaElement>) {
    const { value, selectionStart: end, selectionEnd } = event.currentTarget;
    const typed = /(?<![\p{L}\p{N}])@([^@\n]{0,40})$/u.exec(value.slice(0, end))?.[1];
    const people = typed === undefined || end !== selectionEnd ? [] : suggest(project.members, typed);
    if (people.length === 0) return setTyping(null);
    const start = end - typed!.length - 1;
    if (start !== typing?.start || people[chosen]?.id !== typing.people[chosen]?.id) setChosen(0);
    setTyping({ start, end, people, ...placeOf(event.currentTarget, start) });
  }

  function pick(person: Member) {
    const element = box.current!;
    const { start, end } = typing!;
    const space = /^\s/.test(element.value.slice(end)) ? "" : " ";
    element.setRangeText(`@${person.name}${space}`, start, end, "end");
    setTyping(null);
    // Lets whoever is listening for changes know, as if it had been typed.
    element.dispatchEvent(new Event("input", { bubbles: true }));
  }

  function press(event: KeyboardEvent<HTMLTextAreaElement>) {
    onKeyDown?.(event);
    if (!typing) return;
    const count = typing.people.length;
    if (event.key === "ArrowDown") setChosen((chosen + 1) % count);
    else if (event.key === "ArrowUp") setChosen((chosen + count - 1) % count);
    else if (event.key === "Enter" || event.key === "Tab") pick(typing.people[chosen]!);
    else if (event.key === "Escape") setTyping(null);
    else return;
    event.preventDefault();
    // Escape should close the suggestions, not the panel around them.
    event.stopPropagation();
  }

  return (
    <div className="mention-box">
      <textarea
        {...props}
        ref={box}
        aria-autocomplete="list"
        aria-controls={typing ? listId : undefined}
        aria-activedescendant={typing ? `${listId}-${chosen}` : undefined}
        onInput={look}
        onClick={look}
        onKeyDown={press}
        onBlur={(event) => {
          setTyping(null);
          onBlur?.(event);
        }}
      />
      {typing && (
        <ul id={listId} className="suggestions" role="listbox" aria-label="People" style={{ top: typing.top, left: typing.left }}>
          {typing.people.map((person, index) => (
            <li
              key={person.id}
              id={`${listId}-${index}`}
              role="option"
              aria-selected={index === chosen}
              // Keeps the cursor in the text box.
              onMouseDown={(event) => event.preventDefault()}
              onMouseEnter={() => setChosen(index)}
              onClick={() => pick(person)}
            >
              <Avatar name={person.name} /> {person.name}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** People with a name, or a part of one, that starts with what was typed. */
function suggest(members: Member[], typed: string): Member[] {
  const wanted = typed.toLowerCase();
  const fits = ({ name }: Member) => ` ${name.toLowerCase()}`.includes(` ${wanted}`);
  // A space straight after the @ means it isn't a name.
  return wanted.startsWith(" ") ? [] : members.filter((member) => member.is_active && fits(member)).slice(0, MOST_SUGGESTIONS);
}

/** Where a character is inside a text box, just below its line. Measured with a hidden copy, as browsers don't say. */
function placeOf(box: HTMLTextAreaElement, position: number): { top: number; left: number } {
  const copy = document.createElement("div");
  const style = getComputedStyle(box);
  for (const name of ["font", "letterSpacing", "padding", "border", "boxSizing"] as const) copy.style[name] = style[name];
  Object.assign(copy.style, { position: "absolute", visibility: "hidden", whiteSpace: "pre-wrap", overflowWrap: "break-word", width: `${box.clientWidth}px` });
  copy.textContent = box.value.slice(0, position);
  const marker = document.createElement("span");
  marker.textContent = "@";
  copy.append(marker);
  document.body.append(copy);
  const top = Math.min(marker.offsetTop + marker.offsetHeight - box.scrollTop, box.offsetHeight);
  const left = Math.min(marker.offsetLeft, Math.max(0, box.clientWidth - 220));
  copy.remove();
  return { top, left };
}
