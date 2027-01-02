// The audit log: who signed in, and who changed what people can do. Only administrators see it.

import { useEffect, useState } from "react";
import { type Named, api, messageOf } from "./api";
import { Link } from "./router";
import { Field, Problem } from "./ui";

interface Line {
  id: number;
  at: string;
  name: string;
  kind: string;
  what: string;
}

const KINDS = { sign_in: "Signing in", access: "People and access", settings: "Settings", project: "Projects" };
const TIME = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" });
/** How many lines the server sends at a time. */
const PAGE = 100;

export function AuditLog() {
  const [question, setQuestion] = useState({ kind: "", user_id: "", from: "", to: "" });
  const [people, setPeople] = useState<Named[]>([]);
  const [lines, setLines] = useState<Line[] | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => void api<Named[]>("GET", "/users").then(setPeople, () => {}), []);
  // Anything that isn't chosen is left out.
  const query = new URLSearchParams(Object.entries(question).filter(([, value]) => value)).toString();
  useEffect(() => {
    let isCurrent = true;
    api<Line[]>("GET", `/audit?${query}`).then(
      (found) => {
        if (!isCurrent) return;
        setLines(found);
        setHasMore(found.length === PAGE);
      },
      (cause) => isCurrent && setProblem(messageOf(cause)),
    );
    return () => void (isCurrent = false);
  }, [query]);

  async function loadMore() {
    try {
      const older = await api<Line[]>("GET", `/audit?${query}&before=${lines!.at(-1)!.id}`);
      setLines([...lines!, ...older]);
      setHasMore(older.length === PAGE);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  const change = (changes: Partial<typeof question>) => setQuestion({ ...question, ...changes });
  return (
    <div className="page narrow">
      <p>
        <Link href="/admin">Back to Admin</Link>
      </p>
      <h1>Audit log</h1>
      <p className="muted">Who signed in, and who changed settings or what people can do. Lines are kept for two years.</p>
      <div className="audit-filters">
        <Field label="Show">
          <select value={question.kind} onChange={(event) => change({ kind: event.target.value })}>
            <option value="">Everything</option>
            {Object.entries(KINDS).map(([kind, name]) => (
              <option key={kind} value={kind}>
                {name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Person">
          <select value={question.user_id} onChange={(event) => change({ user_id: event.target.value })}>
            <option value="">Anyone</option>
            {people.map((person) => (
              <option key={person.id} value={person.id}>
                {person.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="From">
          <input type="date" value={question.from} onChange={(event) => change({ from: event.target.value })} />
        </Field>
        <Field label="To">
          <input type="date" value={question.to} onChange={(event) => change({ to: event.target.value })} />
        </Field>
        <a href={`/api/audit/export?${query}`} download>
          Save for Excel
        </a>
      </div>
      <Problem message={problem} />
      {lines?.length === 0 && <p>Nothing found.</p>}
      <ol className="audit" aria-label="Audit log">
        {lines?.map((line) => (
          <li key={line.id}>
            <time className="muted" dateTime={line.at}>
              {TIME.format(new Date(line.at))}
            </time>
            <span>
              {line.name && <strong>{line.name}</strong>} {line.what}.
            </span>
          </li>
        ))}
      </ol>
      {hasMore && <button onClick={() => void loadMore()}>Show older</button>}
    </div>
  );
}
