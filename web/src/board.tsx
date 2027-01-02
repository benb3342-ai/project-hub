import { type DragEvent, useState } from "react";
import { AddWork } from "./add-work";
import { type FullItem, type Item, type ItemChanges, type State, api } from "./api";
import { Card, CardChoices, type CardLook, Definition, FIRST_LOOK, type Fact, factsIn } from "./cards";
import { type Start, isLarge, startChanges } from "./choices";
import { dragProps, useDropList } from "./drag";
import { type Filters, activeRules, asksFor, fieldsToMatch, teamsShown } from "./filter-rules";
import { useFilters } from "./filters";
import { canMove } from "./moves";
import { useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { sprintName } from "./sprints";
import { Popover, linesIn } from "./ui";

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

/** What one person has chosen for a project's board. */
interface Layout {
  cards: CardLook;
  /** The ids of columns, and the keys of lanes, that are folded away. */
  foldedColumns: number[];
  foldedLanes: string[];
}

/** Remembers a person's layout for a project, in this browser. */
function useLayout(storageName: string) {
  const [layout, setLayout] = useState<Layout>(() => ({
    cards: FIRST_LOOK,
    foldedColumns: [],
    foldedLanes: [],
    ...(JSON.parse(localStorage.getItem(storageName) ?? "{}") as Partial<Layout>),
  }));
  function change(changes: Partial<Layout>) {
    const next = { ...layout, ...changes };
    localStorage.setItem(storageName, JSON.stringify(next));
    setLayout(next);
  }
  return [layout, change] as const;
}

/** Adds something to a list, or takes it out if it's there. */
const toggled = <T,>(list: T[], entry: T) => (list.includes(entry) ? list.filter((other) => other !== entry) : [...list, entry]);

export function Board() {
  const { project, items, account, canEdit, attempt } = useProject();
  const { bar, visible, filters, skills } = useFilters();
  const [layout, changeLayout] = useLayout(`board ${account.id} ${project.key}`);
  /** The card being dragged, to remind people what its column asks for. */
  const [dragged, setDragged] = useState<Item | null>(null);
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
        key: `person ${id}`,
        name,
        items: shown.filter((item) => item.assignee_id === id),
        changes: { assignee_id: id },
      }));
    }
    if (groupBy === "epic") {
      const work = shown.filter((item) => item.type !== "epic");
      const epics = [...new Set(work.map(epicOf))];
      return epics.map((epic) => ({
        key: `epic ${epic?.id}`,
        name: epic?.title ?? "No epic",
        items: work.filter((item) => epicOf(item) === epic),
        changes: {},
        epicId: epic?.id,
      }));
    }
    return [{ key: "all", name: "", items: shown, changes: {} }];
  }

  const shownLanes = lanes().filter((lane) => !groupBy || lane.items.length > 0);
  const laneKeys = shownLanes.map((lane) => lane.key);
  const isEveryLaneFolded = laneKeys.every((key) => layout.foldedLanes.includes(key));
  const isFolded = (state: State) => layout.foldedColumns.includes(state.id);
  const foldColumn = (state: State) => changeLayout({ foldedColumns: toggled(layout.foldedColumns, state.id) });
  const widths = { gridTemplateColumns: states.map((state) => (isFolded(state) ? "44px" : "minmax(var(--column), 1fr)")).join(" ") };
  const allFacts = factsIn({ project, items, byId, skills });
  const facts = allFacts.filter((fact) => layout.cards.shown.includes(fact.key));
  const leaving = dragged && project.states.find((state) => state.id === dragged.state_id);
  const reminder = linesIn(leaving?.definition_of_done ?? "");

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
        {groupBy && shownLanes.length > 1 && (
          <button
            onClick={() =>
              changeLayout({
                foldedLanes: [...layout.foldedLanes.filter((key) => !laneKeys.includes(key)), ...(isEveryLaneFolded ? [] : laneKeys)],
              })
            }
          >
            {isEveryLaneFolded ? "Unfold all rows" : "Fold all rows"}
          </button>
        )}
        <CardChoices look={layout.cards} facts={allFacts} onChange={(cards) => changeLayout({ cards })} />
      </div>
      {items.length === 0 && <p className="muted">This board is empty.{canEdit && " Choose “Add work” in a column to start."}</p>}
      <p role="status" className="hidden-work">
        {isAddedHidden && (
          <>
            <Link href={withItem(added.item.key)}>{added.item.key}</Link> was added, but what you've chosen to show leaves it out.
          </>
        )}
      </p>
      <div
        className="board"
        onDragStart={(event: DragEvent) => {
          const id = Number((event.target as Element).closest<HTMLElement>("[data-item]")?.dataset.item);
          // Browsers can give up on a drag if the page changes as it starts.
          setTimeout(() => setDragged(byId.get(id) ?? null));
        }}
        onDragEnd={() => setDragged(null)}
        onDrop={() => setDragged(null)}
      >
        <div className="columns column-names" style={widths}>
          {states.map((state) => (
            <ColumnName
              key={state.id}
              state={state}
              count={shown.filter((item) => item.state_id === state.id).length}
              isFolded={isFolded(state)}
              onFold={() => foldColumn(state)}
            />
          ))}
        </div>
        {shownLanes.map((lane) => {
          const isLaneFolded = layout.foldedLanes.includes(lane.key);
          return (
            <section key={lane.key} aria-label={lane.name || undefined}>
              {lane.name && (
                <h3 className="lane-name">
                  <button
                    className="quiet"
                    aria-expanded={!isLaneFolded}
                    onClick={() => changeLayout({ foldedLanes: toggled(layout.foldedLanes, lane.key) })}
                  >
                    <span aria-hidden="true">{isLaneFolded ? "▸" : "▾"}</span> {lane.name} <span className="muted">{lane.items.length}</span>
                  </button>
                </h3>
              )}
              {!(lane.name && isLaneFolded) && (
                <div className="columns" style={widths}>
                  {states.map((state) => (
                    <Column
                      key={state.id}
                      state={state}
                      lane={lane}
                      look={layout.cards}
                      facts={facts}
                      isClosed={dragged !== null && !canMove(dragged.state_id, state, project, account.id)}
                      onUnfold={isFolded(state) ? () => foldColumn(state) : undefined}
                      sprint={newSprint && sprintName(newSprint, project)}
                      onAdd={(title, start) => add(state, lane, title, start)}
                    />
                  ))}
                </div>
              )}
            </section>
          );
        })}
      </div>
      {leaving && reminder.length > 0 && (
        <div className="leaving" role="status">
          <strong>Before {dragged.key} leaves {leaving.name}</strong>
          <Definition lines={reminder} />
        </div>
      )}
    </div>
  );
}

/**
 * How much work counts towards a column's limit. It covers the whole project, whatever the board is showing,
 * and leaves out epics and features, which stay open while the work in them moves.
 */
const countIn = (state: State, items: Item[]) => items.filter((item) => item.state_id === state.id && !isLarge(item)).length;

const isOverLimit = (state: State, items: Item[]) => state.wip_limit !== null && countIn(state, items) > state.wip_limit;

function ColumnName(props: { state: State; count: number; isFolded: boolean; onFold: () => void }) {
  const { state, count, isFolded, onFold } = props;
  const definition = linesIn(state.definition_of_done);
  if (isFolded) {
    return (
      <div className="column-name">
        <button className="quiet fold" aria-label={`Unfold ${state.name}`} title={`Unfold ${state.name}`} aria-expanded={false} onClick={onFold}>
          <span aria-hidden="true">▸</span> {count}
        </button>
      </div>
    );
  }
  return (
    <div className="column-name">
      <h2>
        <span className={`dot ${state.category}`} /> {state.name} <span className="muted">{count}</span> <LimitCount state={state} />
      </h2>
      {definition.length > 0 && (
        <Popover label="Done when">
          {() => (
            <>
              <strong>Before work leaves {state.name}</strong>
              <Definition lines={definition} />
            </>
          )}
        </Popover>
      )}
      <button className="quiet fold" aria-label={`Fold ${state.name}`} title={`Fold ${state.name}`} aria-expanded onClick={onFold}>
        <span aria-hidden="true">◂</span>
      </button>
    </div>
  );
}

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
  look: CardLook;
  facts: Fact[];
  /** Whether the card being dragged isn't allowed here. */
  isClosed: boolean;
  /** Only given while the column is folded. It still takes cards that are dropped on it. */
  onUnfold?: () => void;
  /** The name of the sprint that added work goes into, if any. */
  sprint?: string;
  onAdd: (title: string, start: Start) => Promise<boolean>;
}) {
  const { state, lane, onUnfold } = props;
  const { items: everything, move, canEdit } = useProject();
  const items = lane.items.filter((item) => item.state_id === state.id);
  const { target, listProps } = useDropList(items, (item, beforeId) =>
    move(item, beforeId, { state_id: state.id, ...lane.changes }),
  );
  const className = `column ${target === null ? "drop-end" : ""} ${isOverLimit(state, everything) ? "over-limit" : ""} ${props.isClosed ? "closed" : ""}`;
  if (onUnfold) {
    // The button above does the same for people who use the keyboard.
    return (
      <ul className={`${className} folded`} aria-label={state.name} onClick={onUnfold} {...listProps}>
        <li>{state.name}</li>
      </ul>
    );
  }
  return (
    <ul className={className} aria-label={state.name} {...listProps}>
      {items.map((item) => (
        <li key={item.id} data-item={item.id} className={target === item.id ? "drop-before" : ""} {...dragProps(item, canEdit, `${item.key} ${item.title}`)}>
          <Card item={item} look={props.look} facts={props.facts} />
        </li>
      ))}
      {canEdit && <AddWork column={state.name} count={items.length} sprint={props.sprint} onAdd={props.onAdd} />}
    </ul>
  );
}
