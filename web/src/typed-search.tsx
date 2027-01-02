// The box for typing a precise search, with suggestions and help. query.ts reads what is typed.

import { useRef } from "react";
import type { Surroundings } from "./filter-rules";
import { readSearch, searchFields, suggestions } from "./query";
import { Popover } from "./ui";

const EXAMPLES = [
  ["person = me and due < friday", "Yours, and due before Friday"],
  ["priority >= high and status not in (Done, Cancelled)", "Urgent or high, and not finished"],
  ["(label = Power or title ~ rack) and points > 3", "Either of two things, and large"],
  ["updated < -14d and is not finished", "Nobody has touched it for two weeks"],
  ["sprint is empty and votes >= 2", "Popular, and not planned yet"],
];

export function TypedSearch(props: { text: string; surroundings: Surroundings; count: number; onChange: (text: string) => void; onClose: () => void }) {
  const { text, surroundings, onChange } = props;
  const box = useRef<HTMLInputElement>(null);
  const { problem } = readSearch(text, surroundings);
  const next = suggestions(text, surroundings);
  function use(search: string) {
    onChange(search);
    box.current?.focus();
  }
  return (
    <div className="typed-search">
      <div className="typed-search-line">
        <input
          ref={box}
          autoFocus
          spellCheck={false}
          autoCapitalize="none"
          maxLength={2000}
          placeholder="person = me and due < friday"
          aria-label="Typed search"
          aria-describedby="typed-search-says"
          aria-invalid={problem !== null}
          value={text}
          onChange={(event) => onChange(event.target.value)}
        />
        <Popover label="Help">
          {(close) => (
            <div className="typed-search-help">
              <p>Say what the work must match. Choose an example to start from it.</p>
              <ul className="menu">
                {EXAMPLES.map(([search, meaning]) => (
                  <li key={search}>
                    <button
                      className="quiet"
                      onClick={() => {
                        close();
                        use(search!);
                      }}
                    >
                      <code>{search}</code>
                      <small className="muted">{meaning}</small>
                    </button>
                  </li>
                ))}
              </ul>
              <p>
                <strong>You can search by</strong> {searchFields(surroundings).map((field) => field.name).join(", ")}.
              </p>
              <p>
                <strong>Compare with</strong> = != &lt; &lt;= &gt; &gt;= and ~ for “contains”, or use <code>in (…)</code>, <code>is empty</code>,{" "}
                <code>is blocked</code>, <code>is overdue</code>, <code>is private</code> and <code>is finished</code>.
              </p>
              <p>
                <strong>Dates</strong> can be 2027-01-31, 31/1/2027, today, tomorrow, yesterday, a day of the week (the next one), or a number of days or weeks from now such as
                +3d or -2w.
              </p>
              <p>Put names in quotation marks if they have “and” or “or” in them.</p>
            </div>
          )}
        </Popover>
        <button className="quiet" aria-label="Close typed search" onClick={props.onClose}>
          ✕
        </button>
      </div>
      <p id="typed-search-says" role="status" className={problem ? "problem" : "muted"}>
        {problem ? `${problem} Until it's right, this search hides nothing.` : text.trim() ? `${props.count} found` : "Start with a name below."}
      </p>
      {next.length > 0 && (
        <div className="next-words" role="group" aria-label="What could come next">
          {next.map((option) => (
            <button key={option.word} onClick={() => use(option.text)}>
              {option.word}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
