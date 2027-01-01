// What each kind of dashboard panel shows.

import { type ReactNode, useEffect, useState } from "react";
import type { Category, Item, Milestone, Panel, PanelKind, PanelSettings, Project, SavedView } from "./api";
import { api, messageOf } from "./api";
import { BurndownChart } from "./burndown";
import { isLarge, typeKey, typesIn } from "./choices";
import { addDays } from "./days";
import { type FilterField, withoutDeletedFields } from "./filter-rules";
import { useMatching } from "./filters";
import { FlowChart } from "./flow";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { MEASURES, TimesChart } from "./times";
import { PRIORITY_NAMES, Problem, formatDate, formatShortDate, localDay, today } from "./ui";
import { TeamVelocity } from "./velocity";

/** How much of a list to show. */
const MOST_LISTED = 8;
/** How many days "soon" and "recently" cover. */
const WEEK = 7;

export const KINDS: Record<PanelKind, { name: string; about: string }> = {
  numbers: { name: "Key numbers", about: "How much work is unfinished, in progress, blocked, overdue and recently finished." },
  count: { name: "Work counted up", about: "Unfinished work by status, person, type or priority." },
  list: { name: "List of work", about: "Overdue or blocked work, or any view shared with the project." },
  milestones: { name: "Milestones", about: "What is coming up, and anything missed." },
  burndown: { name: "Burndown", about: "The work left in a team's running sprint." },
  velocity: { name: "Velocity", about: "How much a team finished in each past sprint." },
  flow: { name: "Cumulative flow", about: "How much work was in each column over time." },
  times: { name: "Cycle or lead time", about: "How long finished work took." },
};

export const GROUPS = { state: "status", person: "person", type: "type", priority: "priority" };

export const LISTS = {
  overdue: "Overdue",
  due_soon: `Due in the next ${WEEK} days`,
  blocked: "Blocked",
  mine: "Assigned to you",
  finished: `Finished in the last ${WEEK} days`,
  view: "A saved view",
};

export const PERIODS: [number, string][] = [
  [30, "30 days"],
  [90, "90 days"],
  [180, "6 months"],
  [365, "A year"],
];

/** A panel's choices, with the usual ones for any left out. */
export const settingsOf = (settings: PanelSettings) => ({ days: 90, group: "state", list: "overdue", measure: "cycle", ...settings }) as const;

const viewOf = (settings: PanelSettings, project: Project): SavedView | undefined => project.views.find((view) => view.id === settings.view_id);

/** The name someone gave a panel, or one that says what it shows. */
export function panelTitle({ kind, title, settings: chosen }: Panel, project: Project): string {
  if (title) return title;
  const settings = settingsOf(chosen);
  const team = project.teams.length > 1 && project.teams.find((option) => option.id === settings.team_id);
  const names: Partial<Record<PanelKind, string>> = {
    count: `Unfinished work by ${GROUPS[settings.group]}`,
    list: settings.list === "view" ? viewOf(settings, project)?.name : LISTS[settings.list],
    times: MEASURES[settings.measure].name,
  };
  return (names[kind] ?? KINDS[kind].name) + (team && ["burndown", "velocity", "flow", "times"].includes(kind) ? `: ${team.name}` : "");
}

export function PanelContent({ panel: { kind, settings: chosen } }: { panel: Panel }) {
  const { project } = useProject();
  const settings = settingsOf(chosen);
  // A team that has since been deleted is as good as none.
  const team = project.teams.find((option) => option.id === settings.team_id);
  switch (kind) {
    case "numbers":
      return <Numbers />;
    case "count":
      return <Count group={settings.group} />;
    case "list":
      return settings.list === "view" ? <ViewList view={viewOf(settings, project)} /> : <WorkList list={settings.list} />;
    case "milestones":
      return <Milestones />;
    case "burndown":
      return <RunningSprint teamId={(team ?? project.teams[0])?.id} />;
    case "velocity":
      return <TeamVelocity teamId={(team ?? project.teams[0])?.id} />;
    case "flow":
      return <FlowChart days={settings.days} teamId={team?.id} />;
    case "times":
      return <TimesChart days={settings.days} teamId={team?.id} measure={settings.measure} />;
  }
}

/** Questions that several panels ask about work. Epics and features only hold other work, so these leave them out. */
function useWork() {
  const { items, stateOf, account } = useProject();
  const categoryOf = (item: Item): Category | undefined => stateOf(item)?.category;
  const work = items.filter((item) => !isLarge(item));
  const unfinished = work.filter((item) => !["done", "cancelled"].includes(categoryOf(item) ?? ""));
  const since = addDays(today(), 1 - WEEK);
  const byDueDate = (a: Item, b: Item) => a.due_date!.localeCompare(b.due_date!);
  return {
    unfinished,
    inProgress: unfinished.filter((item) => categoryOf(item) === "in_progress"),
    blocked: unfinished.filter((item) => item.is_blocked),
    overdue: unfinished.filter((item) => item.due_date && item.due_date < today()).sort(byDueDate),
    due_soon: unfinished.filter((item) => item.due_date && item.due_date >= today() && item.due_date <= addDays(today(), WEEK)).sort(byDueDate),
    mine: unfinished.filter((item) => item.assignee_id === account.id),
    finished: work
      .filter((item) => categoryOf(item) === "done" && localDay(new Date(item.state_since)) >= since)
      .sort((a, b) => b.state_since.localeCompare(a.state_since)),
  };
}

function Numbers() {
  const work = useWork();
  const numbers: [string, number, string?][] = [
    ["Unfinished", work.unfinished.length],
    ["In progress", work.inProgress.length],
    ["Blocked", work.blocked.length, "late"],
    ["Overdue", work.overdue.length, "late"],
    [LISTS.finished, work.finished.length],
  ];
  return (
    <dl className="totals">
      {numbers.map(([name, number, look]) => (
        <div key={name}>
          <dt>{name}</dt>
          <dd>
            <strong className={number > 0 ? look : ""}>{number}</strong>
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** One bar for each status, person, type or priority that has unfinished work. Choosing one opens its work in the table. */
function Count({ group }: { group: keyof typeof GROUPS }) {
  const { project, setFilters } = useProject();
  const { unfinished } = useWork();
  const counted = new Map<string, number>();
  const groupOf = (item: Item): string =>
    ({ state: String(item.state_id), person: String(item.assignee_id ?? "none"), type: typeKey(item), priority: item.priority })[group];
  for (const item of unfinished) counted.set(groupOf(item), (counted.get(groupOf(item)) ?? 0) + 1);

  const options: [string, string][] = {
    state: project.states.map((state): [string, string] => [String(state.id), state.name]),
    person: [...project.members.map((member): [string, string] => [String(member.id), member.name]), ["none", "Unassigned"] as [string, string]],
    type: typesIn(project).map((type): [string, string] => [type.key, type.name]),
    priority: Object.entries(PRIORITY_NAMES),
  }[group];
  const bars = options.filter(([value]) => counted.has(value));
  if (bars.length === 0) return <p className="muted">There is no unfinished work.</p>;

  function open(value: string) {
    const field: FilterField = group === "person" ? "assignee" : group;
    const isOpen = project.states.filter((state) => !["done", "cancelled"].includes(state.category)).map((state) => String(state.id));
    const large = typesIn(project).filter(isLarge).map((type) => type.key);
    const rules = [
      { field, is_not: false, values: [value] },
      ...(field === "state" ? [] : [{ field: "state" as const, is_not: false, values: isOpen }]),
      ...(field === "type" ? [] : [{ field: "type" as const, is_not: true, values: large }]),
    ];
    setFilters({ text: "", rules });
    navigate(`/p/${project.key}/table`);
  }

  const highest = Math.max(...counted.values());
  return (
    <ul className="count-bars">
      {bars.map(([value, name]) => (
        <li key={value}>
          <button className="quiet" title={`Open ${name} in the table`} onClick={() => open(value)}>
            <span className="name">{name}</span>
            <span className="track">
              <span className="count-bar" style={{ width: `${(counted.get(value)! / highest) * 100}%` }} />
              <strong>{counted.get(value)}</strong>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function WorkList({ list }: { list: Exclude<keyof typeof LISTS, "view"> }) {
  return <Rows items={useWork()[list]} />;
}

function ViewList({ view }: { view: SavedView | undefined }) {
  if (!view) return <p className="muted">The view that this showed has been deleted, or is no longer shared.</p>;
  return <ViewRows view={view} />;
}

function ViewRows({ view }: { view: SavedView }) {
  const { project, chooseView } = useProject();
  // Rules about fields that have been deleted would hide everything.
  const { visible } = useMatching(withoutDeletedFields(view.filters, project));
  const openTable = (
    <Link href={`/p/${project.key}/table`} onClick={() => chooseView(view)}>
      Open in the table
    </Link>
  );
  return <Rows items={visible} more={openTable} />;
}

/** The first few work items, and how many more there are. */
function Rows({ items, more }: { items: Item[]; more?: ReactNode }) {
  const { project, stateOf } = useProject();
  const isLate = (item: Item) => item.due_date! < today() && !["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const rest = items.length - MOST_LISTED;
  return (
    <>
      {items.length === 0 && <p className="muted">There is nothing here at the moment.</p>}
      <ul className="rows">
        {items.slice(0, MOST_LISTED).map((item) => (
          <li key={item.id}>
            <Link className="row" href={withItem(item.key)}>
              <ItemIcon item={item} />
              <span className="key">{item.key}</span>
              <span className="title">{item.title}</span>
              {item.due_date && <span className={isLate(item) ? "overdue" : "muted"}>{formatShortDate(item.due_date)}</span>}
              <span className="muted person">{project.members.find((member) => member.id === item.assignee_id)?.name ?? "Unassigned"}</span>
            </Link>
          </li>
        ))}
      </ul>
      {(rest > 0 || more) && (
        <p className="muted">
          {rest > 0 && `And ${rest} more. `}
          {items.length > 0 && more}
        </p>
      )}
    </>
  );
}

function Milestones() {
  const { project, items } = useProject();
  const [milestones, setMilestones] = useState<Milestone[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // `items` changes whenever the project reloads, which keeps this up to date too.
  useEffect(() => {
    let current = true;
    api<{ milestones: Milestone[] }>("GET", `/projects/${project.id}/timeline`).then(
      (loaded) => current && setMilestones(loaded.milestones),
      (cause) => current && setProblem(messageOf(cause)),
    );
    return () => void (current = false);
  }, [project.id, items]);

  if (!milestones) return <Problem message={problem} />;
  const coming = milestones.filter((milestone) => !milestone.is_reached).sort((a, b) => a.date.localeCompare(b.date));
  if (coming.length === 0) return <p className="muted">There are no milestones to reach. Add some on the timeline or calendar.</p>;
  return (
    <>
      <ul className="rows">
        {coming.slice(0, MOST_LISTED).map((milestone) => (
          <li key={milestone.id} className="row">
            <span className="diamond" />
            <span className="title">{milestone.name}</span>
            <span className={milestone.date < today() ? "overdue" : "muted"}>{formatDate(milestone.date)}</span>
          </li>
        ))}
      </ul>
      {coming.length > MOST_LISTED && <p className="muted">And {coming.length - MOST_LISTED} more.</p>}
    </>
  );
}

function RunningSprint({ teamId }: { teamId: number | undefined }) {
  const { project } = useProject();
  const sprint = project.sprints.find((option) => option.status === "active" && option.team_id === teamId);
  if (!sprint) return <p className="muted">No sprint is running.</p>;
  return (
    <>
      <p className="muted">
        {sprint.name}, until {formatDate(sprint.end_date!)}
      </p>
      <BurndownChart sprintId={sprint.id} />
    </>
  );
}
