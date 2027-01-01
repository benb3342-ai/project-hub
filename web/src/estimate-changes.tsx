// Saved versions of an estimate, and what changed between any two of them.

import { useCallback, useEffect, useState } from "react";
import { type Named, api, messageOf } from "./api";
import { type Cost, quantityOf } from "./estimate-costs";
import { type Estimate, type Line, rangeOf } from "./estimates";
import { useProject } from "./project";
import { Link } from "./router";
import { ConfirmButton, Form, Problem, formatTime, textFrom, useMoney } from "./ui";

interface Version extends Named {
  number: number;
  is_approved: boolean;
  created_at: string;
  created_by: number;
  created_by_name: string;
  cost: number;
  hours: number;
}

type Money = (amount: number) => string;

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });
const signed = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2, signDisplay: "exceptZero" });

/** An amount with a plus or minus sign, for a difference. */
export const moneyChange = (amount: number, money: Money) => (amount > 0 ? "+" : "") + money(amount);

/** What a choice of version can be: a saved one, by its id, or the estimate as it is now. */
const NOW = "now";

const nameOf = (version: Version) => `Version ${version.number}${version.name && `, ${version.name}`}${version.is_approved ? " (approved)" : ""}`;

/** Something in an estimate that was added, removed or changed. */
interface Change {
  id: string;
  name: string;
  phase: string;
  before: { hours: number | null; cost: number | null } | null;
  after: { hours: number | null; cost: number | null } | null;
  /** What changed, in words. */
  details: string[];
}

/** Pairs up two lists by id, and then whatever is left over by name, for things that were deleted and added again. */
function pair<T extends { id: number }>(before: T[], after: T[], sameName: (a: T, b: T) => boolean): [T | null, T | null][] {
  const left = [...before];
  const take = (matches: (entry: T) => boolean) => {
    const index = left.findIndex(matches);
    return index < 0 ? null : left.splice(index, 1)[0]!;
  };
  const byId = after.map((entry) => take((other) => other.id === entry.id));
  const found = after.map((entry, index): [T | null, T | null] => [byId[index] ?? take((other) => sameName(other, entry)), entry]);
  return [...found, ...left.map((entry): [T, null] => [entry, null])];
}

const was = (what: string, before: string, after: string) => (before === after ? [] : [`${what} was ${before || "empty"}, now ${after || "empty"}`]);

function lineChanges(before: Line[], after: Line[], money: Money): Change[] {
  const rate = (line: Line) => (line.rate === null ? "none" : `${money(line.rate)} ${line.rate_type === "day" ? "a day" : "an hour"}`);
  return pair(before, after, (a, b) => a.task === b.task && a.phase === b.phase).map(([old, now]) => ({
    id: `task ${(now ?? old)!.id}`,
    name: (now ?? old)!.task,
    phase: (now ?? old)!.phase,
    before: old,
    after: now,
    details:
      old && now
        ? [
            ...was("Name", old.task, now.task),
            ...was("Phase", old.phase, now.phase),
            ...was("Quantity", number.format(old.quantity), number.format(now.quantity)),
            ...was("Hours each", number.format(old.hours_each), number.format(now.hours_each)),
            ...was("Range", rangeOf(old) ?? "", rangeOf(now) ?? ""),
            ...was("Skill", old.skill_name ?? "not chosen", now.skill_name ?? "not chosen"),
            ...was("Rate", rate(old), rate(now)),
            ...(old.basis === now.basis ? [] : ["The basis was reworded"]),
          ]
        : [],
  }));
}

function costChanges(before: Cost[], after: Cost[], money: Money): Change[] {
  const side = (cost: Cost | null) => cost && { hours: null, cost: cost.cost };
  return pair(before, after, (a, b) => a.name === b.name && a.phase === b.phase).map(([old, now]) => ({
    id: `cost ${(now ?? old)!.id}`,
    name: (now ?? old)!.name,
    phase: (now ?? old)!.phase,
    before: side(old),
    after: side(now),
    details:
      old && now
        ? [
            ...was("Name", old.name, now.name),
            ...was("Phase", old.phase, now.phase),
            ...was("Kind", old.kind, now.kind),
            ...was("Quantity", quantityOf(old), quantityOf(now)),
            ...was("Cost of each", money(old.unit_cost), money(now.unit_cost)),
            ...(old.basis === now.basis ? [] : ["The basis was reworded"]),
          ]
        : [],
  }));
}

const isChange = (change: Change) => !change.before || !change.after || change.details.length > 0 || change.before.cost !== change.after.cost;

export function EstimateChanges({ id }: { id: number }) {
  const { project, account, isAdmin } = useProject();
  const money = useMoney();
  const [current, setCurrent] = useState<Estimate | null>(null);
  const [versions, setVersions] = useState<Version[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [from, setFrom] = useState<string | null>(null);
  const [to, setTo] = useState(NOW);
  const [contents, setContents] = useState<Record<string, Estimate>>({});

  const reload = useCallback(async () => {
    const [estimate, saved] = await Promise.all([api<Estimate>("GET", `/estimates/${id}`), api<Version[]>("GET", `/estimates/${id}/versions`)]);
    setCurrent(estimate);
    setVersions(saved);
  }, [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  // An approved estimate is the same as the version that approving it saved, so start with the one before.
  const usual = versions[current?.approved_at && versions.length > 1 && versions[0]!.is_approved ? 1 : 0];
  const isSaved = (choice: string | null) => versions.some((version) => String(version.id) === choice);
  const before = from !== null && isSaved(from) ? from : String(usual?.id ?? NOW);
  const after = isSaved(to) ? to : NOW;

  // A saved version never changes, so each is only asked for once.
  useEffect(() => {
    for (const choice of [before, after]) {
      if (choice === NOW || contents[choice]) continue;
      api<Estimate>("GET", `/estimate-versions/${choice}`).then(
        (loaded) => setContents((known) => ({ ...known, [choice]: loaded })),
        (cause) => setProblem(messageOf(cause)),
      );
    }
  }, [before, after, contents]);

  if (!current) return <Problem message={problem} />;
  const contentOf = (choice: string) => (choice === NOW ? current : contents[choice]);
  const [old, now] = [contentOf(before), contentOf(after)];

  return (
    <div className="page estimate">
      <p>
        <Link href={`/p/${project.key}/estimates/${id}`}>Back to the estimate</Link>
      </p>
      <header className="page-header">
        <h2>Versions of {current.name}</h2>
      </header>
      <p className="muted">Save a version before you change an estimate, and see here what changed and by how much. Approving an estimate saves one for you.</p>
      <Problem message={problem} />
      <Form
        className="settings-line"
        submit="Save a version now"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", `/estimates/${id}/versions`, { name: textFrom(data, "name") });
          await reload();
        }}
      >
        <input name="name" maxLength={100} aria-label="Name for the version (optional)" placeholder="Name (optional), such as Sent to customer" size={38} />
      </Form>

      {versions.length > 0 && (
        <>
          <ul className="rows versions-list">
            {versions.map((version) => (
              <li key={version.id} className="row">
                <span className="title">{nameOf(version)}</span>
                <span className="muted">
                  {version.created_by_name}, {formatTime(version.created_at)}
                </span>
                <span>{money(version.cost)}</span>
                {(isAdmin || (version.created_by === account.id && !version.is_approved)) && (
                  <ConfirmButton
                    label={`Delete version ${version.number}`}
                    question={`Delete ${nameOf(version)}? The estimate itself doesn't change. This can't be undone.`}
                    onConfirm={async () => {
                      await api("DELETE", `/estimate-versions/${version.id}`);
                      await reload();
                    }}
                  />
                )}
              </li>
            ))}
          </ul>
          <section aria-label="What changed">
            <h3>What changed</h3>
            <div className="toolbar">
              {(
                [
                  ["From", before, setFrom],
                  ["To", after, setTo],
                ] as const
              ).map(([label, value, choose]) => (
                <label key={label} className="check">
                  {label}
                  <select value={value} onChange={(event) => choose(event.target.value)}>
                    {label === "To" && <option value={NOW}>As it is now</option>}
                    {versions.map((version) => (
                      <option key={version.id} value={version.id}>
                        {nameOf(version)}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
            </div>
            {old && now && <Differences before={old} after={now} money={money} />}
          </section>
        </>
      )}
    </div>
  );
}

function Differences({ before, after, money }: { before: Estimate; after: Estimate; money: Money }) {
  const changes = [...lineChanges(before.lines, after.lines, money), ...costChanges(before.costs, after.costs, money)].filter(isChange);
  const extras = (["contingency", "margin"] as const).filter((name) => before[name] !== after[name] || before[`${name}_cost`] !== after[`${name}_cost`]);
  const difference = after.cost - before.cost;
  const reworded = before.assumptions !== after.assumptions;
  const side = (value: number | null | undefined, write: (value: number) => string) => (value === null || value === undefined ? "" : write(value));

  return (
    <>
      <dl className="figures">
        <div>
          <dt>Cost</dt>
          <dd>
            {money(after.cost)}
            <div className={difference > 0 ? "overdue" : "muted"}>
              {difference === 0 ? "The same" : `${moneyChange(difference, money)}${before.cost > 0 ? ` (${signed.format(Math.round((difference / before.cost) * 1000) / 10)}%)` : ""}`}
            </div>
          </dd>
        </div>
        <div>
          <dt>Hours</dt>
          <dd>
            {number.format(after.hours)}
            <div className="muted">{after.hours === before.hours ? "The same" : signed.format(after.hours - before.hours)}</div>
          </dd>
        </div>
      </dl>
      {before.name !== after.name && (
        <p>
          The estimate was called <strong>{before.name}</strong>.
        </p>
      )}
      {reworded && (
        <div className="home-columns">
          {(
            [
              ["Assumptions before", before],
              ["Assumptions after", after],
            ] as const
          ).map(([title, { assumptions }]) => (
            <section key={title}>
              <h4>{title}</h4>
              <p className="plain-text">{assumptions || "None"}</p>
            </section>
          ))}
        </div>
      )}
      {changes.length + extras.length === 0 ? (
        <p className="muted">{reworded || before.name !== after.name ? "No tasks or costs changed." : "Nothing changed between these two."}</p>
      ) : (
        <div className="table-scroll">
          <table className="lines changes">
            <thead>
              <tr>
                <th>What</th>
                <th className="number">Hours before</th>
                <th className="number">Hours after</th>
                <th className="number">Cost before</th>
                <th className="number">Cost after</th>
                <th className="number">Difference</th>
              </tr>
            </thead>
            <tbody>
              {changes.map((change) => (
                <tr key={change.id}>
                  <td className="task">
                    {change.name} {change.phase && <span className="tag">{change.phase}</span>} {!change.before && <ins>Added</ins>}
                    {!change.after && <del>Removed</del>}
                    {change.details.map((detail) => (
                      <div key={detail} className="muted">
                        {detail}
                      </div>
                    ))}
                  </td>
                  <td className="number">{side(change.before?.hours, number.format)}</td>
                  <td className="number">{side(change.after?.hours, number.format)}</td>
                  <td className="number">{side(change.before?.cost, money)}</td>
                  <td className="number">{side(change.after?.cost, money)}</td>
                  <td className="number">{moneyChange((change.after?.cost ?? 0) - (change.before?.cost ?? 0), money)}</td>
                </tr>
              ))}
              {extras.map((name) => (
                <tr key={name}>
                  <td className="task">
                    {name === "margin" ? "Margin" : "Contingency"}
                    {was("Percentage", `${number.format(before[name])}%`, `${number.format(after[name])}%`).map((detail) => (
                      <div key={detail} className="muted">
                        {detail}
                      </div>
                    ))}
                  </td>
                  <td />
                  <td />
                  <td className="number">{money(before[`${name}_cost`])}</td>
                  <td className="number">{money(after[`${name}_cost`])}</td>
                  <td className="number">{moneyChange(after[`${name}_cost`] - before[`${name}_cost`], money)}</td>
                </tr>
              ))}
              <tr className="sum">
                <th scope="row">Total</th>
                <td className="number">{number.format(before.hours)}</td>
                <td className="number">{number.format(after.hours)}</td>
                <td className="number">{money(before.cost)}</td>
                <td className="number">{money(after.cost)}</td>
                <td className="number">{moneyChange(difference, money)}</td>
              </tr>
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
