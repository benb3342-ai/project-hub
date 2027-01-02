// The cards on a board: what they show, their colours, and the definition of done of the column they're in.

import type { ReactNode } from "react";
import type { Concern, Item, Project } from "./api";
import { TickedOff } from "./checklists";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { type Surroundings, columnsOf } from "./table";
import { ICONS } from "./type-icons";
import { People } from "./helpers";
import { Lock } from "./private";
import { Popover, PriorityIcon, formatDate, formatShortDate, localDay, today } from "./ui";

/** What one person has chosen to see on cards. */
export interface CardLook {
  /** Keys from `DETAILS` and `factsIn`. */
  shown: string[];
  isCompact: boolean;
}

/** The details that have a place of their own on a card. */
const DETAILS = {
  key: "Number",
  labels: "Labels",
  priority: "Priority",
  due_date: "Due date",
  age: "Time in column",
  checks: "Ticked off",
  points: "Points",
  votes: "Votes",
  assignee: "Assignee",
};

export const FIRST_LOOK: CardLook = { shown: Object.keys(DETAILS), isCompact: false };

/** Anything else a card can show, as a name and a value. */
export interface Fact {
  key: string;
  name: string;
  show: (item: Item) => ReactNode;
}

/** The facts to choose from are columns of the table, including the project's own fields. */
export function factsIn(around: Surroundings): Fact[] {
  const { project, skills } = around;
  return Object.entries(columnsOf(project))
    .filter(
      ([key]) =>
        ["parent", "sprint", "hours", "start_date"].includes(key) ||
        (key === "team" && project.teams.length > 1) ||
        (key === "skill" && skills.length > 0) ||
        key.startsWith("field:"),
    )
    .map(([key, column]) => ({ key, name: column.name, show: (item) => column.show(item, around) }));
}

export const CONCERN_NAMES: Record<Concern, string> = { blocked: "Blocked", overdue: "Overdue", urgent: "Urgent" };

/** Why an unfinished card needs attention, most pressing first, leaving out reasons the project gives no colour. */
function concernsOf(item: Item, project: Project): Concern[] {
  const applies: Record<Concern, boolean> = {
    blocked: item.is_blocked,
    overdue: item.due_date !== null && item.due_date < today(),
    urgent: item.priority === "urgent",
  };
  return (Object.keys(CONCERN_NAMES) as Concern[]).filter((concern) => applies[concern] && project.card_colours[concern]);
}

export function Card({ item, look, facts }: { item: Item; look: CardLook; facts: Fact[] }) {
  const { project, stateOf, canEdit } = useProject();
  const has = (key: keyof typeof DETAILS) => look.shown.includes(key);
  const isFinished = ["done", "cancelled"].includes(stateOf(item)?.category ?? "");
  const concerns = isFinished ? [] : concernsOf(item, project);
  const labels = has("labels") ? project.labels.filter((label) => item.label_ids.includes(label.id)) : [];
  const avatar = has("assignee") && (item.assignee_id !== null || item.helper_ids.length > 0) && <People item={item} />;
  const title = <span className="title">{item.title}</span>;
  const known = facts.map(({ key, name, show }) => ({ key, name, value: show(item) })).filter(({ value }) => value || value === 0);
  const reasons = concerns.length > 0 && (
    <span key="concerns" className="concerns">
      {concerns.map((concern) => (
        <span key={concern} className={`colour-${project.card_colours[concern]}`}>
          {CONCERN_NAMES[concern]}
        </span>
      ))}
    </span>
  );
  const end = [
    look.isCompact && reasons,
    has("priority") && item.priority !== "none" && <PriorityIcon key="priority" priority={item.priority} />,
    has("due_date") && item.due_date && (
      <span key="due" className={!isFinished && item.due_date < today() ? "overdue" : "muted"}>
        {formatShortDate(item.due_date)}
      </span>
    ),
    has("age") && !isFinished && <Age key="age" item={item} column={stateOf(item)?.name ?? ""} />,
    <span key="space" className="space" />,
    has("checks") && item.checks > 0 && <TickedOff key="checks" item={item} />,
    has("votes") && item.votes > 0 && (
      <span key="votes" className="muted" title={`${item.votes} ${item.votes === 1 ? "vote" : "votes"}`}>
        ▲ {item.votes}
      </span>
    ),
    has("points") && item.points !== null && (
      <span key="points" className="points" title={`${item.points} points`}>
        {item.points}
      </span>
    ),
  ].filter(Boolean);

  return (
    <Link
      className={`card ${look.isCompact ? "compact" : ""} ${concerns[0] ? `coloured colour-${project.card_colours[concerns[0]]}` : ""}`}
      href={withItem(item.key)}
      draggable={false}
      aria-describedby={canEdit ? "how-to-move" : undefined}
      title={look.isCompact ? item.title : undefined}
    >
      <span className="card-top">
        <ItemIcon item={item} /> {item.is_private && <Lock />} {has("key") && <span className="key">{item.key}</span>}
        {look.isCompact && title}
        {look.isCompact && labels.length > 0 && (
          <span className="compact-labels">
            {labels.map((label) => (
              <span key={label.id} className="dot" style={{ background: label.colour }} role="img" aria-label={label.name} title={label.name} />
            ))}
          </span>
        )}
        {look.isCompact && avatar}
      </span>
      {!look.isCompact && reasons}
      {!look.isCompact && title}
      {!look.isCompact && labels.length > 0 && (
        <span className="labels">
          {labels.map((label) => (
            <span key={label.id} className="label">
              <span className="dot" style={{ background: label.colour }} /> {label.name}
            </span>
          ))}
        </span>
      )}
      {known.length > 0 && (
        <span className="facts">
          {known.map(({ key, name, value }) => (
            <span key={key}>
              <span className="muted">{name}:</span> {value}
            </span>
          ))}
        </span>
      )}
      {(end.length > 1 || (avatar && !look.isCompact)) && (
        <span className="card-end">
          {end}
          {!look.isCompact && avatar}
        </span>
      )}
    </Link>
  );
}

/** How long a card has been in its column, in days on the calendar. */
function Age({ item, column }: { item: Item; column: string }) {
  const arrived = localDay(new Date(item.state_since));
  // Never below nothing, in case the server's clock is ahead.
  const days = Math.max(0, Math.round((Date.parse(today()) - Date.parse(arrived)) / 86_400_000));
  return (
    <span className="age" title={`In ${column} since ${formatDate(arrived)}`}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path fillRule="evenodd" d={ICONS.clock!.path} />
      </svg>
      {days} {days === 1 ? "day" : "days"}
    </span>
  );
}

/** Lets someone choose what their cards show. */
export function CardChoices({ look, facts, onChange }: { look: CardLook; facts: Fact[]; onChange: (look: CardLook) => void }) {
  const choices = [...Object.entries(DETAILS), ...facts.map(({ key, name }) => [key, name] as const)];
  return (
    <Popover label="Cards">
      {() => (
        <div className="filter-choices">
          <label className="check">
            <input type="checkbox" checked={look.isCompact} onChange={(event) => onChange({ ...look, isCompact: event.target.checked })} />
            Compact
          </label>
          <strong>Show on cards</strong>
          <ul>
            {choices.map(([key, name]) => (
              <li key={key}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={look.shown.includes(key)}
                    onChange={(event) =>
                      onChange({ ...look, shown: event.target.checked ? [...look.shown, key] : look.shown.filter((other) => other !== key) })
                    }
                  />
                  {name}
                </label>
              </li>
            ))}
          </ul>
          <button className="quiet" onClick={() => onChange(FIRST_LOOK)}>
            Back to normal
          </button>
        </div>
      )}
    </Popover>
  );
}

/** What a column's definition of done asks for. */
export function Definition({ lines }: { lines: string[] }) {
  return (
    <ul className="definition-lines">
      {lines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  );
}
