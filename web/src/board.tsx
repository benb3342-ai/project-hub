import { useState } from "react";
import { AddWork } from "./add-work";
import { type FullItem, type Item, type ItemChanges, type State, api } from "./api";
import { TickedOff } from "./checklists";
import { type Start, isLarge, startChanges } from "./choices";
import { dragProps, useDropList } from "./drag";
import { type Filters, activeRules, asksFor, fieldsToMatch, teamsShown } from "./filter-rules";
import { useFilters } from "./filters";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { sprintName } from "./sprints";
import { Avatar, PriorityIcon, formatShortDate, today } from "./ui";

interface Lane {
  key: string;
  name: string;
  items: Item[];
  /** What dropping a card in this lane sets, besides its column. */
  changes: ItemChanges;
  /** The epic that work added in this lane belongs to. */
  epicId?: number;
}

/** The last work item added here, and what the board was showing at the time. */
interface Added {
  item: Item;
  filters: Filters;
  scope: string;
}

export function Board() {
  const { project, items, account, canEdit, attempt } = useProject();
  const { bar, visible, filters } = useFilters();
  const teams = teamsShown(filters, project);
  const running = project.sprints.filter((sprint) => sprint.status === "active" && teams.includes(sprint.team_id));
  const [chosen, setChosen] = useState<string | null>(null);
  const [groupBy, setGroupBy] = useState("");
  const [added, setAdded] = useState<Added | null>(null);

  // Start on the running sprints, if there are any. Filtering by sprint takes over from this.
  const hasSprintFilter = activeRules(filters).some((rule) => rule.field === "sprint");
  const scope = hasSprintFilter ? "all" : (chosen ?? (running.length > 0 ? "running" : "all"));
  const inScope = {
    all: () => true,
    running: (item: Item) => running.some((sprint) => sprint.id === item.sprint_id),
  }[scope] ?? ((item: Item) => item.sprint_id === Number(scope));
  const shown = visible.filter(inScope);
  // An empty "cancelled" column is only clutter.
  const states = project.states.filter(
    (state) => state.category !== "cancelled" || shown.some((item) => item.state_id === state.id),
  );

  /** The sprint that new work must join to be on show, if it needs one. */
  function sprintForNewWork() {
    const open = project.sprints.filter((sprint) => sprint.status !== "completed" && teams.includes(sprint.team_id));
    const isRunning = scope === "running" || asksFor(filters, "sprint", "running");
    const choices = hasSprintFilter
      ? asksFor(filters, "sprint") && !asksFor(filters, "sprint", "none")
        ? open.filter((sprint) => asksFor(filters, "sprint", String(sprint.id)) || (isRunning && sprint.status === "active"))
        : []
      : isRunning
        ? running
        : open.filter((sprint) => String(sprint.id) === scope);
    // When several teams have a sprint running, prefer the person's own.
    const isMine = (teamId: number) => project.teams.some((team) => team.id === teamId && team.member_ids.includes(account.id));
    return choices.find((sprint) => isMine(sprint.team_id)) ?? choices[0];
  }
  const newSprint = sprintForNewWork();

  /** Says whether it worked. */
  async function add(state: State, lane: Lane, title: string, start: Start): Promise<boolean> {
    const matching = fieldsToMatch(filters, account, project);
    let isAdded = false;
    await attempt(async () => {
      const item = await api<FullItem>("POST", `/projects/${project.id}/items`, {
        ...matching,
        ...lane.changes,
        parent_id: matching.parent_id ?? lane.epicId ?? null,
        ...(newSprint ? { sprint_id: newSprint.id } : teams.length === 1 && { team_id: teams[0] }),
        title,
        ...startChanges(start),
        state_id: state.id,
      });
      setAdded({ item, filters, scope });
      isAdded = true;
      // A template has gaps to fill in.
      if (start.template) navigate(withItem(item.key));
    });
    return isAdded;
  }
  const isAddedHidden =
    added?.filters === filters &&
    added.scope === scope &&
    items.some((item) => item.id === added.item.id) &&
    !shown.some((item) => item.id === added.item.id);

  const byId = new Map(items.map((item) => [item.id, item]));
  function epicOf(item: Item): Item | undefined {
    let current: Item | undefined = item;
    while (current && current.type !== "epic") current = current.parent_id === null ? undefined : byId.get(current.parent_id);
    return current;
  }

  function lanes(): Lane[] {
    if (groupBy === "person") {
      const people = [...project.members.map(({ id, name }) => ({ id: id as number | null, name })), { id: null, name: "Unassigned" }];
      return people.map(({ id, name }) => ({
        key: String(id),
        name,
        items: shown.filter((item) => item.assignee_id === id),
        changes: { assignee_id: id },
      }));
    }
    if (groupBy === "epic") {
      const work = shown.filter((item) => item.type !== "epic");
      const epics = [...new Set(work.map(epicOf))];
      return epics.map((epic) => ({
        key: String(epic?.id),
        name: epic?.title ?? "No epic",
        items: work.filter((item) => epicOf(item) === epic),
        changes: {},
        epicId: epic?.id,
      }));
    }
    return [{ key: "all", name: "", items: shown, changes: {} }];
  }

  return (
    <div className="board-page">
      <div className="toolbar">
        {bar}
        {!hasSprintFilter && (
          <label>
            Show{" "}
            <select value={scope} onChange={(event) => setChosen(event.target.value)}>
              <option value="all">All work</option>
              {(running.length > 0 || scope === "running") && <option value="running">Running {running.length > 1 ? "sprints" : "sprint"}</option>}
              {project.sprints
                .filter((sprint) => sprint.status !== "completed")
                .map((sprint) => (
                  <option key={sprint.id} value={sprint.id}>
                    {sprintName(sprint, project)}
                  </option>
                ))}
            </select>
          </label>
        )}
        <label>
          Group by{" "}
          <select value={groupBy} onChange={(event) => setGroupBy(event.target.value)}>
            <option value="">Nothing</option>
            <option value="person">Person</option>
            <option value="epic">Epic</option>
          </select>
        </label>
      </div>
      {items.length === 0 && <p className="muted">This board is empty.{canEdit && " Choose “Add work” in a column to start."}</p>}
      <p role="status" className="hidden-work">
        {isAddedHidden && (
          <>
            <Link href={withItem(added.item.key)}>{added.item.key}</Link> was added, but what you've chosen to show leaves it out.
          </>
        )}
      </p>
      <div className="board">
        <div className="columns column-names">
          {states.map((state) => (
            <h2 key={state.id}>
              <span className={`dot ${state.category}`} /> {state.name}{" "}
              <span className="muted">{shown.filter((item) => item.state_id === state.id).length}</span>{" "}
              <LimitCount state={state} />
            </h2>
          ))}
        </div>
        {lanes()
          .filter((lane) => !groupBy || lane.items.length > 0)
          .map((lane) => (
            <section key={lane.key} aria-label={lane.name || undefined}>
              {lane.name && <h3 className="lane-name">{lane.name}</h3>}
              <div className="columns">
                {states.map((state) => (
                  <Column
                    key={state.id}
                    state={state}
                    lane={lane}
                    sprint={newSprint && sprintName(newSprint, project)}
                    onAdd={(title, start) => add(state, lane, title, start)}
                  />
                ))}
              </div>
            </section>
          ))}
      </div>
    </div>
  );
}

/**
 * How much work counts towards a column's limit. It covers the whole project, whatever the board is showing,
 * and leaves out epics and features, which stay open while the work in them moves.
 */
const countIn = (state: State, items: Item[]) => items.filter((item) => item.state_id === state.id && !isLarge(item)).length;

const isOverLimit = (state: State, items: Item[]) => state.wip_limit !== null && countIn(state, items) > state.wip_limit;

function LimitCount({ state }: { state: State }) {
  const { items } = useProject();
  if (state.wip_limit === null) return null;
  const count = countIn(state, items);
  const isOver = isOverLimit(state, items);
  return (
    <span
      className={`limit-count ${isOver ? "over" : ""}`}
      title={`${count} in this column across the whole project, leaving out epics and features. The limit is ${state.wip_limit}.`}
    >
      {isOver ? "Over limit" : "Limit"} {count}/{state.wip_limit}
    </span>
  );
}

function Column(props: {
  state: State;
  lane: Lane;
  /** The name of the sprint that added work goes into, if any. */
  sprint?: string;
  onAdd: (title: string, start: Start) => Promise<boolean>;
}) {
  const { state, lane } = props;
  const { items: everything, move, canEdit } = useProject();
  const items = lane.items.filter((item) => item.state_id === state.id);
  const { target, listProps } = useDropList(items, (item, beforeId) =>
    move(item, beforeId, { state_id: state.id, ...lane.changes }),
  );
  return (
    <ul className={`column ${target === null ? "drop-end" : ""} ${isOverLimit(state, everything) ? "over-limit" : ""}`} aria-label={state.name} {...listProps}>
      {items.map((item) => (
        <li key={item.id} data-item={item.id} className={target === item.id ? "drop-before" : ""} {...dragProps(item, canEdit)}>
          <Card item={item} />
        </li>
      ))}
      {canEdit && <AddWork column={state.name} count={items.length} sprint={props.sprint} onAdd={props.onAdd} />}
    </ul>
  );
}

function Card({ item }: { item: Item }) {
  const { project, stateOf } = useProject();
  const assignee = project.members.find((member) => member.id === item.assignee_id);
  const labels = project.labels.filter((label) => item.label_ids.includes(label.id));
  const finished = ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  return (
    <Link className="card" href={withItem(item.key)} draggable={false}>
      <span className="card-top">
        <ItemIcon item={item} /> <span className="key">{item.key}</span>
      </span>
      <span className="title">{item.title}</span>
      {labels.length > 0 && (
        <span className="labels">
          {labels.map((label) => (
            <span key={label.id} className="label">
              <span className="dot" style={{ background: label.colour }} /> {label.name}
            </span>
          ))}
        </span>
      )}
      <span className="card-end">
        <PriorityIcon priority={item.priority} />
        {item.due_date && (
          <span className={!finished && item.due_date < today() ? "overdue" : "muted"}>{formatShortDate(item.due_date)}</span>
        )}
        <span className="space" />
        <TickedOff item={item} />
        {item.points !== null && <span className="points" title={`${item.points} points`}>{item.points}</span>}
        {assignee && <Avatar name={assignee.name} />}
      </span>
    </Link>
  );
}
