// The work that each milestone needs: how far along it is, and what might miss the date.

import type { Item, Milestone } from "./api";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { count, formatDate, today } from "./ui";

/** How far along the work for a milestone is. Cancelled work isn't counted. */
export interface Progress {
  done: number;
  left: Item[];
  /** What is left that has dates after the milestone. */
  late: Item[];
}

/**
 * Works out each milestone's progress. Linking an epic or other parent links everything inside it too,
 * unless that has a milestone of its own. Parents aren't counted themselves, so nothing counts twice.
 */
export function progressOf(items: Item[], isIn: (item: Item, ...categories: string[]) => boolean): (milestone: Milestone) => Progress {
  const byId = new Map(items.map((item) => [item.id, item]));
  function milestoneOf(item: Item): number | null {
    const parent = byId.get(item.parent_id ?? 0);
    return item.milestone_id ?? (parent ? milestoneOf(parent) : null);
  }
  const counted = items.filter((item) => !isIn(item, "cancelled"));
  const byMilestone = Map.groupBy(counted, milestoneOf);
  return ({ id, date }) => {
    const work = byMilestone.get(id) ?? [];
    const parents = new Set(work.map((item) => item.parent_id));
    const pieces = work.filter((item) => !parents.has(item.id));
    const left = pieces.filter((item) => !isIn(item, "done"));
    return { done: pieces.length - left.length, left, late: left.filter((item) => (item.due_date ?? item.start_date ?? "") > date) };
  };
}

/** `progressOf` for the project that is open. */
export function useProgress() {
  const { items, stateOf } = useProject();
  return progressOf(items, (item, ...categories) => categories.includes(stateOf(item)?.category ?? ""));
}

/** Says how much is done, such as "3 of 8 done". */
export const progressWords = ({ done, left }: Progress) => (done + left.length === 0 ? "No work linked" : `${done} of ${done + left.length} done`);

/** Chooses what a work item is needed for. Milestones that have been reached are left out, unless it has one already. */
export const milestonesFor = (milestones: Milestone[], item?: Item) =>
  milestones.filter((milestone) => !milestone.is_reached || milestone.id === item?.milestone_id);

/** Shown under the timeline: what is left before each milestone that hasn't been reached. */
export function MilestoneList({ onEdit }: { onEdit: (milestone: Milestone) => void }) {
  const { project, canEdit } = useProject();
  const progress = useProgress();
  const coming = project.milestones.filter((milestone) => !milestone.is_reached);
  if (coming.length === 0) return null;
  return (
    <section className="milestone-list" aria-label="Work for each milestone">
      <h2>Before each milestone</h2>
      {canEdit && <p className="muted">To link work, open it and choose a milestone. Linking an epic or other parent links everything inside it.</p>}
      {coming.map((milestone) => {
        const found = progress(milestone);
        const total = found.done + found.left.length;
        const hours = found.left.reduce((sum, item) => sum + Math.max(0, (item.hours ?? 0) - item.hours_spent), 0);
        return (
          <details key={milestone.id} open={found.late.length > 0}>
            <summary>
              <span className="diamond" />
              <strong>{milestone.name}</strong>
              <span className={milestone.date < today() ? "overdue" : "muted"}>{formatDate(milestone.date)}</span>
              {total > 0 && <progress max={total} value={found.done} aria-label={`Progress towards ${milestone.name}`} />}
              <span>{progressWords(found)}</span>
              {hours > 0 && <span className="muted">{count(Math.round(hours * 10) / 10, "hour")} left</span>}
              {found.late.length > 0 && <span className="overdue">{count(found.late.length, "work item")} planned after it</span>}
            </summary>
            {found.left.length > 0 && (
              <ul className="rows" aria-label={`Left before ${milestone.name}`}>
                {found.left.map((item) => (
                  <li key={item.id}>
                    <Link className="row" href={withItem(item.key)}>
                      <ItemIcon item={item} />
                      <span className="key">{item.key}</span>
                      <span className="title">{item.title}</span>
                      <span className={found.late.includes(item) ? "overdue" : "muted"}>{item.due_date ? `Due ${formatDate(item.due_date)}` : "No due date"}</span>
                    </Link>
                  </li>
                ))}
              </ul>
            )}
            {canEdit && (
              <button className="quiet" onClick={() => onEdit(milestone)}>
                Edit milestone
              </button>
            )}
          </details>
        );
      })}
    </section>
  );
}
