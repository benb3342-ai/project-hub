// Time reports: recorded hours added up by person, project, skill, week and more.

import { useEffect, useState } from "react";
import { type Named, type ProjectSummary, api, messageOf } from "./api";
import { MONTH, addDays, dayNumber, weekday } from "./days";
import { Field, Problem, formatDate, formatShortDate, today } from "./ui";

const GROUPS = { person: "Person", project: "Project", skill: "Skill needed", item: "Work item", kind: "Kind of time", day: "Day", week: "Week", month: "Month" };
type Group = keyof typeof GROUPS;

interface Report {
  columns: string[];
  rows: { key: string; name: string; hours: number; cells: (number | null)[] }[];
}

interface Question {
  from: string;
  to: string;
  rows: Group;
  columns: Group | "";
  project_id: string;
  user_id: string;
  /** "true" to leave out time that nobody has approved. */
  is_approved: string;
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

/** The periods people ask about most, and how to work out their first and last days. */
const PERIODS: Record<string, () => [string, string]> = {
  "This week": () => {
    const monday = addDays(today(), -weekday(dayNumber(today())));
    return [monday, addDays(monday, 6)];
  },
  "Last week": () => {
    const monday = addDays(today(), -weekday(dayNumber(today())) - 7);
    return [monday, addDays(monday, 6)];
  },
  "This month": () => {
    const first = `${today().slice(0, 7)}-01`;
    return [first, addDays(`${addDays(first, 31).slice(0, 7)}-01`, -1)];
  },
  "Last month": () => {
    const last = addDays(`${today().slice(0, 7)}-01`, -1);
    return [`${last.slice(0, 7)}-01`, last];
  },
  "This year": () => [`${today().slice(0, 4)}-01-01`, `${today().slice(0, 4)}-12-31`],
};

function nameOf(name: string, group: Group, isShort = false): string {
  if (group === "month") return MONTH.format(new Date(`${name}-01`));
  if (group === "week" || group === "day") return isShort ? formatShortDate(name) : `${group === "week" ? "Week of " : ""}${formatDate(name)}`;
  return name;
}

export function TimeReport({ projects }: { projects: ProjectSummary[] }) {
  const [question, setQuestion] = useState<Question>(() => {
    const [from, to] = PERIODS["This month"]!();
    return { from, to, rows: "person", columns: "week", project_id: "", user_id: "", is_approved: "" };
  });
  const [answer, setAnswer] = useState<{ question: Question; report: Report } | null>(null);
  const [people, setPeople] = useState<Named[]>([]);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => void api<Named[]>("GET", "/time-report/people").then(setPeople, (cause) => setProblem(messageOf(cause))), []);
  // Anything that isn't chosen is left out.
  const query = new URLSearchParams(Object.entries(question).filter(([, value]) => value)).toString();
  useEffect(() => {
    let isCurrent = true;
    api<Report>("GET", `/time-report?${query}`).then(
      (report) => {
        if (!isCurrent) return;
        setAnswer({ question, report });
        setProblem(null);
      },
      (cause) => isCurrent && setProblem(messageOf(cause)),
    );
    return () => void (isCurrent = false);
    // `query` says everything that `question` does.
  }, [query]);

  const change = (changes: Partial<Question>) => setQuestion({ ...question, ...changes });
  const period = Object.keys(PERIODS).find((name) => PERIODS[name]!().join() === `${question.from},${question.to}`) ?? "";
  const groups = (not: string) =>
    (Object.keys(GROUPS) as Group[])
      .filter((group) => group !== not)
      .map((group) => (
        <option key={group} value={group}>
          {GROUPS[group]}
        </option>
      ));
  const named = (options: Named[]) =>
    options.map((option) => (
      <option key={option.id} value={option.id}>
        {option.name}
      </option>
    ));

  return (
    <>
      <div className="report-choices">
        <Field label="Period">
          <select
            value={period}
            onChange={(event) => {
              const [from, to] = PERIODS[event.target.value]!();
              change({ from, to });
            }}
          >
            {!period && <option value="">Dates you chose</option>}
            {Object.keys(PERIODS).map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </Field>
        <Field label="From">
          <input type="date" value={question.from} onChange={(event) => event.target.value && change({ from: event.target.value })} />
        </Field>
        <Field label="To">
          <input type="date" value={question.to} onChange={(event) => event.target.value && change({ to: event.target.value })} />
        </Field>
        <Field label="A row for each">
          <select value={question.rows} onChange={(event) => change({ rows: event.target.value as Group, columns: event.target.value === question.columns ? "" : question.columns })}>
            {groups("")}
          </select>
        </Field>
        <Field label="A column for each">
          <select value={question.columns} onChange={(event) => change({ columns: event.target.value as Group })}>
            <option value="">Only totals</option>
            {groups(question.rows)}
          </select>
        </Field>
        <Field label="Project">
          <select value={question.project_id} onChange={(event) => change({ project_id: event.target.value })}>
            <option value="">All of yours</option>
            {named(projects)}
          </select>
        </Field>
        <Field label="Person">
          <select value={question.user_id} onChange={(event) => change({ user_id: event.target.value })}>
            <option value="">Everyone</option>
            {named(people)}
          </select>
        </Field>
        <Field label="Approval">
          <select value={question.is_approved} onChange={(event) => change({ is_approved: event.target.value })}>
            <option value="">All time</option>
            <option value="true">Only approved time</option>
          </select>
        </Field>
      </div>
      <Problem message={problem} />
      {answer && !problem && (
        <ReportTable {...answer} />
      )}
      {answer && !problem && answer.report.rows.length > 0 && (
        <div className="buttons">
          <a className="button" href={`/api/time-report/export?${query}`} download>
            Export this table
          </a>
          <a className="button" href={`/api/time-report/entries/export?${query}`} download>
            Export every entry
          </a>
          <span className="muted">Saves a CSV file for Excel.</span>
        </div>
      )}
    </>
  );
}

function ReportTable({ question, report }: { question: Question; report: Report }) {
  const { rows, columns } = report;
  if (rows.length === 0) return <p className="muted">Nobody has recorded any time that matches.</p>;
  const across = question.columns;
  const most = Math.max(...rows.map((row) => row.hours));
  const sum = (hours: (number | null)[]) => number.format(hours.reduce<number>((total, each) => total + (each ?? 0), 0));
  return (
    <div className="table-scroll">
      <table className="lines time-report">
        <thead>
          <tr>
            <th>{GROUPS[question.rows]}</th>
            {across && columns.map((name, index) => <th key={index} className="number">{nameOf(name, across, true)}</th>)}
            <th className="number">Hours</th>
            {!across && <th aria-hidden="true" />}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key}>
              <td className="task">{nameOf(row.name, question.rows)}</td>
              {row.cells.map((hours, index) => (
                <td key={index} className="number">
                  {hours === null ? "" : number.format(hours)}
                </td>
              ))}
              <td className="number">
                <strong>{number.format(row.hours)}</strong>
              </td>
              {!across && (
                <td className="share-bar" aria-hidden="true">
                  <div className="count-bar" style={{ width: `${(row.hours / most) * 100}%` }} />
                </td>
              )}
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="sum">
            <th scope="row">Total</th>
            {columns.map((_, index) => (
              <td key={index} className="number">
                {sum(rows.map((row) => row.cells[index] ?? null))}
              </td>
            ))}
            <td className="number">{sum(rows.map((row) => row.hours))}</td>
            {!across && <td />}
          </tr>
        </tfoot>
      </table>
    </div>
  );
}
