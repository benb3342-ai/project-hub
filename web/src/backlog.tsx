import { type ReactNode, useState } from "react";
import { type FullItem, type Item, type Sprint, api } from "./api";
import { TickedOff } from "./checklists";
import { dragProps, useDropList } from "./drag";
import { type Start, isLarge, startChanges, startOfTitle, startsIn } from "./choices";
import { Tick, useChosen } from "./choosing";
import { asksFor, teamsShown } from "./filter-rules";
import { useFilters } from "./filters";
import { ImportButton } from "./import";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { CompleteSprint, STATUS_NAMES, SprintForm, sprintDates, sprintName } from "./sprints";
import { StartSelect } from "./templates";
import { Avatar, PriorityIcon } from "./ui";

type Choosing = Pick<ReturnType<typeof useChosen>, "chosen" | "choose">;

export function Backlog() {
  const { project, canEdit, stateOf } = useProject();
  const { bar, visible, active, filters, skills } = useFilters();
  const [creating, setCreating] = useState(false);

  const teams = teamsShown(filters, project);
  // New work goes to the team being looked at, when there is just one.
  const teamId = teams.length === 1 ? teams[0]! : null;
  // Finished work is left out, unless someone filters by status to find it.
  const isHidden = (item: Item) => !asksFor(filters, "state") && ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const work = visible.filter((item) => !isLarge(item));
  const large = visible.filter((item) => isLarge(item) && !isHidden(item));
  const open = project.sprints
    .filter((sprint) => teams.includes(sprint.team_id) && (sprint.status !== "completed" || asksFor(filters, "sprint", String(sprint.id))))
    .sort((a, b) => Number(b.status === "active") - Number(a.status === "active"));

  const inSprints = open.map((sprint) => work.filter((item) => item.sprint_id === sprint.id));
  const waiting = work.filter((item) => item.sprint_id === null && !isHidden(item));
  const { chosen, choose, chosenBar } = useChosen([...inSprints.flat(), ...waiting, ...large], skills);

  return (
    <div className="page">
      <div className="toolbar">
        {bar}
        {canEdit && <button onClick={() => setCreating(true)}>New sprint</button>}
        {canEdit && <ImportButton />}
      </div>
      {open.map((sprint, index) => (
        <SprintSection key={sprint.id} sprint={sprint} items={inSprints[index]!} chosen={chosen} choose={choose} />
      ))}
      <Section
        title="Backlog"
        items={waiting}
        chosen={chosen}
        choose={choose}
        sprintId={null}
        teamId={teamId}
        empty={active ? "Nothing in the backlog matches." : "The backlog is empty. Add the first piece of work below."}
      />
      <Section
        title="Epics and features"
        items={large}
        chosen={chosen}
        choose={choose}
        sprintId={null}
        teamId={teamId}
        isForLarge
        empty={active ? "No epics or features match." : "Use epics and features to group related work."}
      />
      {creating && <SprintForm onClose={() => setCreating(false)} />}
      {chosenBar}
    </div>
  );
}

function SprintSection({ sprint, ...list }: { sprint: Sprint; items: Item[] } & Choosing) {
  const { project, canEdit, attempt } = useProject();
  const [dialog, setDialog] = useState<"edit" | "complete" | null>(null);
  return (
    <>
      <Section
        title={sprintName(sprint, project)}
        isClosed={sprint.status === "completed"}
        note={[STATUS_NAMES[sprint.status], sprintDates(sprint), sprint.goal].filter(Boolean).join(" · ")}
        {...list}
        sprintId={sprint.id}
        empty="Drag work here to plan this sprint."
        actions={
          canEdit && sprint.status !== "completed" && (
            <>
              <button className="quiet" onClick={() => setDialog("edit")}>
                Edit
              </button>
              {sprint.status === "planned" ? (
                <button onClick={() => attempt(() => api("POST", `/sprints/${sprint.id}/start`))}>Start sprint</button>
              ) : (
                <button onClick={() => setDialog("complete")}>Complete sprint</button>
              )}
            </>
          )
        }
      />
      {dialog === "edit" && <SprintForm sprint={sprint} onClose={() => setDialog(null)} />}
      {dialog === "complete" && <CompleteSprint sprint={sprint} onClose={() => setDialog(null)} />}
    </>
  );
}

function Section(props: Choosing & {
  title: string;
  note?: string;
  items: Item[];
  sprintId: number | null;
  /** The team new work goes to. A sprint already says which. */
  teamId?: number | null;
  empty: string;
  /** True for the list of epics and features. */
  isForLarge?: boolean;
  actions?: ReactNode;
  /** True for a sprint that has finished, which can't take more work. */
  isClosed?: boolean;
}) {
  const { items, sprintId } = props;
  const { project, move, canEdit, attempt } = useProject();
  const points = items.reduce((total, item) => total + (item.points ?? 0), 0);
  const { target, listProps } = useDropList(
    items,
    (item, beforeId) => move(item, beforeId, item.sprint_id === sprintId ? {} : { sprint_id: sprintId }),
    // Epics and features span many sprints, so they stay in their own list.
    (item) => !props.isClosed && isLarge(item) === Boolean(props.isForLarge),
  );
  return (
    <section className="backlog-section">
      <header>
        <h2>{props.title}</h2>
        <span className="muted">
          {items.length} {items.length === 1 ? "item" : "items"}
          {points > 0 && `, ${points} points`}
          {props.note && ` · ${props.note}`}
        </span>
        <span className="space" />
        {props.actions}
      </header>
      <ul aria-label={props.title} className={`rows ${target === null ? "drop-end" : ""}`} {...listProps}>
        {items.length === 0 && <li className="muted empty-row">{props.empty}</li>}
        {items.map((item) => (
          <li key={item.id} data-item={item.id} className={target === item.id ? "drop-before" : ""} {...dragProps(item, canEdit, `${item.key} ${item.title}`)}>
            {canEdit && <Tick item={item} isChosen={props.chosen.has(item.id)} choose={props.choose} />}
            <Row item={item} />
          </li>
        ))}
      </ul>
      {canEdit && !props.isClosed && (
        <QuickAdd
          section={props.title}
          starts={startsIn(project).filter((start) => isLarge(start) === Boolean(props.isForLarge))}
          onAdd={(title, start) =>
            attempt(async () => {
              const changes = { title, ...startChanges(start), sprint_id: sprintId, ...(props.teamId && { team_id: props.teamId }) };
              const { key } = await api<FullItem>("POST", `/projects/${project.id}/items`, changes);
              // A template has gaps to fill in.
              if (start.template) navigate(withItem(key));
            })
          }
        />
      )}
    </section>
  );
}

function Row({ item }: { item: Item }) {
  const { project, items, stateOf, canEdit } = useProject();
  const assignee = project.members.find((member) => member.id === item.assignee_id);
  const parent = items.find((other) => other.id === item.parent_id);
  return (
    <Link className="row" href={withItem(item.key)} draggable={false} aria-describedby={canEdit ? "how-to-move" : undefined}>
      <ItemIcon item={item} />
      <span className="key">{item.key}</span>
      <span className="title">{item.title}</span>
      {parent && <span className="tag parent">{parent.title}</span>}
      <TickedOff item={item} />
      <PriorityIcon priority={item.priority} />
      <span className="tag">{stateOf(item)?.name}</span>
      {item.points !== null && <span className="points" title={`${item.points} points`}>{item.points}</span>}
      {assignee && <Avatar name={assignee.name} />}
    </Link>
  );
}

export function QuickAdd(props: { section: string; starts: Start[]; onAdd: (title: string, start: Start) => Promise<void> }) {
  const [title, setTitle] = useState("");
  const [key, setKey] = useState("");
  // Starts on a built-in story or epic, and goes back to it if the chosen type is deleted.
  const start = props.starts.find((option) => option.key === key) ?? props.starts[0]!;
  return (
    <form
      className="quick-add"
      onSubmit={(event) => {
        event.preventDefault();
        if (!title.trim()) return;
        setTitle(startOfTitle(start));
        void props.onAdd(title, start);
      }}
    >
      <StartSelect
        label="Type of new item"
        starts={props.starts}
        value={start}
        onChoose={(next) => {
          setKey(next.key);
          if (title === startOfTitle(start)) setTitle(startOfTitle(next));
        }}
      />
      <input
        aria-label={`Add to ${props.section}`}
        placeholder="Type a title and press Enter to add"
        maxLength={300}
        value={title}
        onChange={(event) => setTitle(event.target.value)}
      />
    </form>
  );
}
