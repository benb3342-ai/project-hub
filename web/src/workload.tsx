// Who has too much or too little to do, week by week.

import { useEffect, useState } from "react";
import { type Item, type Workload, api, messageOf } from "./api";
import { addDays } from "./days";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { LevelButton } from "./what-if";
import { Avatar, Problem, count, formatDate, formatShortDate, today } from "./ui";

const round = (hours: number) => Math.round(hours * 10) / 10;

/** Below this much of their time, someone has room for more. */
const LIGHT = 0.5;

/** How full a week is, as a word for its colour. */
function fullness(needed: number, available: number): "away" | "over" | "light" | "good" {
  // Rounding shouldn't make a full week look too full.
  if (needed > available + 0.05) return "over";
  if (available === 0) return "away";
  return needed < available * LIGHT ? "light" : "good";
}

const WORDS = { away: "away", over: "too much", light: "has room", good: "about right" };

export function WorkloadScreen() {
  const { project, items } = useProject();
  const [workload, setWorkload] = useState<Workload | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [opened, setOpened] = useState<{ person: number; week: number } | null>(null);
  // `items` changes whenever the project reloads, which keeps this up to date too.
  useEffect(() => {
    let current = true;
    api<Workload>("GET", `/projects/${project.id}/workload?from=${today()}`).then(
      (loaded) => current && setWorkload(loaded),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [project.id, items]);
  if (!workload) return <Problem message={problem} />;

  const byId = new Map(items.map((item) => [item.id, item]));
  const nameOf = (id: number) => project.members.find((member) => member.id === id)?.name ?? "";
  const chosen = workload.people.find((person) => person.user_id === opened?.person);
  const unplanned = workload.people.flatMap((person) => person.items.filter((work) => !work.weeks)).flatMap((work) => byId.get(work.id) ?? []);

  return (
    <section>
      <LevelButton />
      <p className="muted">
        The hours left on each person's work, spread over its dates, against the hours they can work. Work without dates uses its sprint's.
        Holidays and days off are left out. Choose a week to see the work in it.
      </p>
      <ul className="workload-key" aria-label="What the colours mean">
        {(["over", "good", "light", "away"] as const).map((kind) => (
          <li key={kind}>
            <span className={`swatch ${kind}`} /> {{ over: "Too much", good: "About right", light: "Less than half full", away: "Away" }[kind]}
          </li>
        ))}
      </ul>
      <div className="workload">
        <table>
          <thead>
            <tr>
              <th scope="col">Person</th>
              {workload.weeks.map((monday) => (
                <th key={monday} scope="col">
                  {formatShortDate(monday)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {workload.people.map((person) => (
              <tr key={person.user_id}>
                <th scope="row">
                  <span className="person">
                    <Avatar name={nameOf(person.user_id)} /> {nameOf(person.user_id)}
                  </span>
                </th>
                {workload.weeks.map((monday, week) => {
                  const needed = person.items.reduce((sum, work) => sum + (work.weeks?.[week] ?? 0), person.elsewhere[week] ?? 0);
                  const available = person.available[week] ?? 0;
                  const kind = fullness(needed, available);
                  const isOpen = opened?.person === person.user_id && opened.week === week;
                  return (
                    <td key={monday}>
                      <button
                        className={`load ${kind}`}
                        aria-pressed={isOpen}
                        aria-label={`${nameOf(person.user_id)}, week of ${formatShortDate(monday)}: ${round(needed)} of ${round(available)} hours, ${WORDS[kind]}`}
                        onClick={() => setOpened(isOpen ? null : { person: person.user_id, week })}
                      >
                        <strong>{round(needed)}</strong>
                        <span>of {round(available)} h</span>
                      </button>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {chosen && opened && (
        <section aria-label="Work in the chosen week">
          <h2>
            {nameOf(chosen.user_id)}, {formatShortDate(workload.weeks[opened.week]!)} to {formatDate(addDays(workload.weeks[opened.week]!, 6))}
          </h2>
          <WorkList
            work={chosen.items.flatMap(({ id, weeks }) => {
              const [item, hours] = [byId.get(id), weeks?.[opened.week] ?? 0];
              return item && hours > 0 ? [{ item, words: `${round(hours)} h this week` }] : [];
            })}
            elsewhere={chosen.elsewhere[opened.week] ?? 0}
          />
        </section>
      )}
      {unplanned.length > 0 && (
        <details className="unplanned">
          <summary>{count(unplanned.length, "work item")} not counted, with no hours or no dates</summary>
          <WorkList
            work={unplanned.map((item) => ({
              item,
              words: `${nameOf(item.assignee_id ?? 0)}, ${item.hours === null ? "no hours" : "no dates"}`,
            }))}
            elsewhere={0}
          />
        </details>
      )}
    </section>
  );
}

function WorkList({ work, elsewhere }: { work: { item: Item; words: string }[]; elsewhere: number }) {
  if (work.length === 0 && elsewhere === 0) return <p className="muted">No work planned.</p>;
  return (
    <>
      <ul className="rows">
        {work.map(({ item, words }) => (
          <li key={item.id}>
            <Link className="row" href={withItem(item.key)}>
              <ItemIcon item={item} />
              <span className="key">{item.key}</span>
              <span className="title">{item.title}</span>
              <span className="muted">{words}</span>
            </Link>
          </li>
        ))}
      </ul>
      {elsewhere > 0 && <p className="muted">And {round(elsewhere)} hours of work in other projects.</p>}
    </>
  );
}
