// The planning board: a row for each team, a column for each sprint, and lines for what teams need from each other.

import { Fragment, useLayoutEffect, useRef, useState } from "react";
import { type Interval, type Item, type Milestone, type Sprint, api } from "./api";
import { QuickAdd } from "./backlog";
import { isLarge, startChanges, startsIn } from "./choices";
import { dragProps, useDropList } from "./drag";
import type { PlanningData } from "./planning";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { SprintForm } from "./sprints";
import { formatShortDate } from "./ui";

/** How a dependency looks, from when the two pieces of work are planned to finish. */
type Standing = "finished" | "in-time" | "same" | "late" | "unplanned";

const STANDING_NAMES: Record<Standing, string> = {
  finished: "Finished",
  "in-time": "In time",
  same: "Same sprint",
  late: "Too late",
  unplanned: "Not planned yet",
};

interface Need {
  /** The work that waits, and the other team's work it waits for. */
  item: Item;
  waitsFor: Item;
  standing: Standing;
}


export function PlanningBoard({ interval, data }: { interval: Interval; data: PlanningData }) {
  const { project, items, canEdit, attempt, stateOf } = useProject();
  const byId = new Map(items.map((item) => [item.id, item]));
  const sprintOf = new Map(project.sprints.map((sprint) => [sprint.id, sprint]));
  const inInterval = new Set(data.features.filter((feature) => feature.interval_id === interval.id).map((feature) => feature.id));
  const isHere = (item: Item) => inInterval.has(item.id) || sprintOf.get(item.sprint_id ?? 0)?.interval_id === interval.id;

  function standingOf(item: Item, waitsFor: Item): Standing {
    if (stateOf(waitsFor)?.category === "done") return "finished";
    const [due, needed] = [waitsFor, item].map((one) => sprintOf.get(one.sprint_id ?? 0)?.start_date);
    if (!due || !needed) return "unplanned";
    return due < needed ? "in-time" : due === needed ? "same" : "late";
  }

  const needs = data.dependencies.flatMap(({ item_id, waits_for_id }): Need[] => {
    const [item, waitsFor] = [byId.get(item_id), byId.get(waits_for_id)];
    if (!item || !waitsFor || item.team_id === waitsFor.team_id || !(isHere(item) || isHere(waitsFor))) return [];
    return [{ item, waitsFor, standing: standingOf(item, waitsFor) }];
  });
  // Besides features, show only the work that ties two teams together.
  const shared = new Set(needs.flatMap((need) => [need.item.id, need.waitsFor.id]));
  const shown = items.filter((item) => item.type === "feature" || shared.has(item.id));
  const waiting = items.filter((item) => inInterval.has(item.id) && item.sprint_id === null);

  const place = (item: Item, sprint: Sprint | null) => {
    if (item.sprint_id !== (sprint?.id ?? null)) void attempt(() => api("PATCH", `/items/${item.id}`, { sprint_id: sprint?.id ?? null }));
  };

  return (
    <>
      <div className="planning-board">
        <div className="planning-grid" style={{ gridTemplateColumns: `130px repeat(${interval.steps.length}, minmax(170px, 1fr))` }}>
          <div />
          {interval.steps.map((step, index) => (
            <div key={step.iteration} className="planning-step">
              <h2>{step.name}</h2>
              <span className="muted">
                {formatShortDate(step.start_date)} to {formatShortDate(step.end_date)}
              </span>
              {data.milestones
                .filter((milestone) => isDuring(milestone, interval, index))
                .map((milestone) => (
                  <span key={milestone.id} className={`planning-milestone ${milestone.is_reached ? "reached" : ""}`}>
                    <span className="diamond" /> {milestone.name}, {formatShortDate(milestone.date)}
                  </span>
                ))}
            </div>
          ))}
          {project.teams.map((team) => {
            const sprints = project.sprints.filter((sprint) => sprint.interval_id === interval.id && sprint.team_id === team.id);
            return (
              <Fragment key={team.id}>
                <div className="planning-team">
                  <h3>{team.name}</h3>
                  {canEdit && sprints.length < interval.steps.length && (
                    <button onClick={() => attempt(() => api("POST", `/intervals/${interval.id}/sprints`, { team_id: team.id }))}>
                      Add sprints
                    </button>
                  )}
                </div>
                {interval.steps.map((step) => {
                  const sprint = sprints.find((one) => one.iteration === step.iteration);
                  return sprint ? (
                    <Cell key={step.iteration} sprint={sprint} team={team.name} items={shown.filter((item) => item.sprint_id === sprint.id)} onPlace={place} />
                  ) : (
                    <div key={step.iteration} />
                  );
                })}
              </Fragment>
            );
          })}
          <Lines needs={needs} />
        </div>
      </div>
      <Waiting interval={interval} items={waiting} onPlace={place} />
      <Needs needs={needs} />
    </>
  );
}

/** Whether a milestone falls in a step, counting the days up to the next one. */
function isDuring(milestone: Milestone, interval: Interval, index: number): boolean {
  const [step, next] = [interval.steps[index]!, interval.steps[index + 1]];
  return milestone.date >= step.start_date && (next ? milestone.date < next.start_date : milestone.date <= step.end_date);
}

function Cell(props: { sprint: Sprint; team: string; items: Item[]; onPlace: (item: Item, sprint: Sprint) => void }) {
  const { sprint } = props;
  const { items, canEdit, stateOf } = useProject();
  const [isEditing, setEditing] = useState(false);
  const { target, listProps } = useDropList(props.items, (item) => props.onPlace(item, sprint));
  const load = items
    .filter((item) => item.sprint_id === sprint.id && !isLarge(item) && stateOf(item)?.category !== "cancelled")
    .reduce((total, item) => total + (item.points ?? 0), 0);
  const isOver = sprint.capacity !== null && load > sprint.capacity;
  const words = `${load}${sprint.capacity === null ? "" : ` of ${sprint.capacity}`} points`;
  return (
    <div className={`planning-cell ${target === undefined ? "" : "drop-here"}`} {...listProps}>
      <button
        className={`load ${isOver ? "overdue" : "muted"}`}
        disabled={!canEdit || sprint.status === "completed"}
        title="Set how many points the team can manage"
        aria-label={`${props.team}, ${sprint.name}: ${words}${isOver ? ", over capacity" : ""}`}
        onClick={() => setEditing(true)}
      >
        {words}
      </button>
      <ul aria-label={`${props.team}, ${sprint.name}`}>
        {props.items.map((item) => (
          <li key={item.id} data-item={item.id} {...dragProps(item, canEdit && sprint.status !== "completed", `${item.key} ${item.title}`)}>
            <Note item={item} />
          </li>
        ))}
      </ul>
      {isEditing && <SprintForm sprint={sprint} onClose={() => setEditing(false)} />}
    </div>
  );
}

function Note({ item }: { item: Item }) {
  const { items, stateOf } = useProject();
  const parts = items.filter((other) => other.parent_id === item.id && stateOf(other)?.category !== "cancelled");
  const finished = parts.filter((part) => stateOf(part)?.category === "done").length;
  return (
    <Link className={`card note ${item.type}`} href={withItem(item.key)} draggable={false}>
      <span className="card-top">
        <ItemIcon item={item} /> <span className="key">{item.key}</span>
        <span className="space" />
        <span className="muted">{parts.length > 0 ? `${finished} of ${parts.length} done` : stateOf(item)?.name}</span>
      </span>
      <span className="title">{item.title}</span>
    </Link>
  );
}

/** Features in this interval that no team has put in a sprint yet. */
function Waiting(props: { interval: Interval; items: Item[]; onPlace: (item: Item, sprint: null) => void }) {
  const { project, canEdit, attempt } = useProject();
  // Other work is only here because of its sprint, so it belongs back in the backlog instead.
  const { target, listProps } = useDropList(props.items, (item) => props.onPlace(item, null), (item) => item.type === "feature");
  return (
    <section className="waiting">
      <h2>Features to place</h2>
      <ul className={target === undefined ? "" : "drop-here"} aria-label="Features to place" {...listProps}>
        {props.items.length === 0 && <li className="muted">Every feature in {props.interval.name} is in a sprint. Add more here, or from Features.</li>}
        {props.items.map((item) => (
          <li key={item.id} data-item={item.id} {...dragProps(item, canEdit, `${item.key} ${item.title}`)}>
            <Note item={item} />
          </li>
        ))}
      </ul>
      {canEdit && (
        <>
          <p className="muted">Drag each one to the team and sprint that should finish it, or open it and choose the sprint.</p>
          <QuickAdd
            section="features to place"
            starts={startsIn(project).filter((option) => option.type === "feature")}
            onAdd={(title, start) => attempt(() => api("POST", `/projects/${project.id}/items`, { title, ...startChanges(start), interval_id: props.interval.id }))}
          />
        </>
      )}
    </section>
  );
}

/** The same dependencies as the lines, in words. */
function Needs({ needs }: { needs: Need[] }) {
  const { project } = useProject();
  const order: Standing[] = ["late", "same", "unplanned", "in-time", "finished"];
  const teamOf = (item: Item) => project.teams.find((team) => team.id === item.team_id)?.name;
  const link = (item: Item) => (
    <>
      <Link href={withItem(item.key)}>{item.title}</Link>
      <br />
      <span className="muted">
        {item.key}, {teamOf(item)}
      </span>
    </>
  );
  return (
    <section>
      <h2>What teams need from each other</h2>
      {needs.length === 0 ? (
        <p className="muted">Nothing yet. Open a work item and choose the other team's work under Links.</p>
      ) : (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>This work</th>
                <th>Waits for</th>
                <th>Will it be ready?</th>
              </tr>
            </thead>
            <tbody>
              {needs
                .toSorted((a, b) => order.indexOf(a.standing) - order.indexOf(b.standing))
                .map(({ item, waitsFor, standing }) => (
                  <tr key={`${item.id} ${waitsFor.id}`}>
                    <td>{link(item)}</td>
                    <td>{link(waitsFor)}</td>
                    <td>
                      <span className={`standing ${standing}`}>{STANDING_NAMES[standing]}</span>
                    </td>
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}

interface Line {
  key: string;
  standing: Standing;
  path: string;
  tip: string;
}

/** Draws a line from each piece of work to the one waiting for it, wherever the browser has put them. */
function Lines({ needs }: { needs: Need[] }) {
  const drawing = useRef<SVGSVGElement>(null);
  const [lines, setLines] = useState<Line[]>([]);

  useLayoutEffect(() => {
    const grid = drawing.current?.parentElement;
    if (!grid) return;
    function measure() {
      const origin = grid!.getBoundingClientRect();
      const boxOf = (item: Item) => grid!.querySelector(`[data-item="${item.id}"]`)?.getBoundingClientRect();
      const next = needs.flatMap(({ item, waitsFor, standing }): Line[] => {
        const [from, to] = [boxOf(waitsFor), boxOf(item)];
        if (!from || !to) return [];
        const startY = from.top + from.height / 2 - origin.top;
        const endY = to.top + to.height / 2 - origin.top;
        const key = `${waitsFor.id} ${item.id}`;
        // Join the sides that face each other. Within one column, curve round the right-hand side.
        const isBackwards = to.right <= from.left;
        const isSameColumn = Math.abs(from.left - to.left) < 2;
        const startX = (isBackwards ? from.left : from.right) - origin.left;
        const endX = (isBackwards || isSameColumn ? to.right : to.left) - origin.left;
        const out = isBackwards ? -1 : 1;
        const side = isBackwards || isSameColumn ? 1 : -1;
        const bend = isSameColumn ? 24 : 40;
        return [
          {
            key,
            standing,
            path: `M${startX} ${startY}C${startX + out * bend} ${startY} ${endX + side * bend} ${endY} ${endX + side * 4} ${endY}`,
            tip: `M${endX + side * 7} ${endY - 4}L${endX} ${endY}L${endX + side * 7} ${endY + 4}z`,
          },
        ];
      });
      // Only draw again if something moved.
      setLines((current) => (JSON.stringify(current) === JSON.stringify(next) ? current : next));
    }
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(grid);
    return () => observer.disconnect();
  }, [needs]);

  return (
    <svg ref={drawing} className="planning-lines" aria-hidden="true">
      {lines.map((line) => (
        <g key={line.key} className={line.standing}>
          <path className="arrow" d={line.path} />
          <path className="arrow-tip" d={line.tip} />
        </g>
      ))}
    </svg>
  );
}
