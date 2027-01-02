// The table: every work item as a row, with cells people can change where they are.

import { type FocusEvent, type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { FieldValue, Item, ItemChanges, Named, OwnField, Priority, Project } from "./api";
import { assignableTo, parentsFor, sprintsFor, typeChanges, typeKey, typeOf, typesIn } from "./choices";
import { TickedOff } from "./checklists";
import { Tick, useChosen } from "./choosing";
import { ExportMenu } from "./export";
import { useFilters } from "./filters";
import { ImportButton } from "./import";
import { Lock } from "./private";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { milestonesFor, releasesFor } from "./milestones";
import { sprintName } from "./sprints";
import { PRIORITY_NAMES, Popover, PriorityIcon, formatDate, today } from "./ui";

/** How many rows to draw at first, and to add each time, so that big projects stay quick. */
const ROWS_AT_ONCE = 200;

export interface Surroundings {
  project: Project;
  items: Item[];
  byId: Map<number, Item>;
  skills: Named[];
}

type Save = (changes: ItemChanges) => void;

export interface Column {
  name: string;
  isNumber?: boolean;
  /** What to sort by. Rows with nothing here always go last. */
  order: (item: Item, around: Surroundings) => string | number | null;
  show: (item: Item, around: Surroundings) => ReactNode;
  /** The control for changing it. Columns without one can only be read. */
  edit?: (item: Item, around: Surroundings, save: Save) => ReactNode;
}

const helperNames = (item: Item, project: Project) =>
  item.helper_ids
    .map((id) => nameIn(project.members, id))
    .filter(Boolean)
    .join(", ") || null;
const nameIn = (list: Named[], id: number | null) => list.find((option) => option.id === id)?.name ?? null;
const placeIn = (list: Named[], id: number | null) => (id === null ? null : list.findIndex((option) => option.id === id));

const COLUMNS = {
  title: {
    name: "Title",
    order: (item) => item.title,
    show: (item) => item.title,
    edit: (item, _, save) => (
      <TypedCell type="text" value={item.title} maxLength={300} onSave={(title) => title.trim() && save({ title: title.trim() })} />
    ),
  },
  type: {
    name: "Type",
    order: (item, { project }) => typesIn(project).findIndex((type) => type.key === typeKey(item)),
    show: (item, { project }) => (
      <>
        <ItemIcon item={item} /> {typeOf(item, project).name}
      </>
    ),
    edit: (item, { project }, save) => {
      const types = typesIn(project);
      return (
        <WordCell
          value={typeKey(item)}
          options={types.map((type) => [type.key, type.name])}
          onSave={(key) => save(typeChanges(types.find((type) => type.key === key)!))}
        />
      );
    },
  },
  state: {
    name: "Status",
    order: (item, { project }) => placeIn(project.states, item.state_id),
    show: (item, { project }) => {
      const state = project.states.find((option) => option.id === item.state_id);
      return (
        <>
          <span className={`dot ${state?.category}`} /> {state?.name}
        </>
      );
    },
    edit: (item, { project }, save) => <IdCell value={item.state_id} options={project.states} onSave={(id) => save({ state_id: id! })} />,
  },
  assignee: {
    name: "Assignee",
    order: (item, { project }) => nameIn(project.members, item.assignee_id),
    show: (item, { project }) => nameIn(project.members, item.assignee_id),
    edit: (item, { project }, save) => (
      <IdCell value={item.assignee_id} options={assignableTo(project, item)} none="Unassigned" onSave={(id) => save({ assignee_id: id })} />
    ),
  },
  helpers: {
    name: "Helpers",
    order: (item, { project }) => helperNames(item, project),
    show: (item, { project }) => helperNames(item, project),
  },
  priority: {
    name: "Priority",
    order: (item) => (item.priority === "none" ? null : Object.keys(PRIORITY_NAMES).indexOf(item.priority)),
    show: (item) =>
      item.priority !== "none" && (
        <>
          <PriorityIcon priority={item.priority} /> {PRIORITY_NAMES[item.priority]}
        </>
      ),
    edit: (item, _, save) => <WordCell value={item.priority} options={Object.entries(PRIORITY_NAMES)} onSave={(priority) => save({ priority: priority as Priority })} />,
  },
  sprint: {
    name: "Sprint",
    order: (item, { project }) => nameIn(project.sprints, item.sprint_id),
    show: (item, { project }) => {
      const sprint = project.sprints.find((option) => option.id === item.sprint_id);
      return sprint && sprintName(sprint, project);
    },
    edit: (item, { project }, save) => (
      <IdCell value={item.sprint_id} options={sprintsFor(project, item)} none="Backlog" onSave={(id) => save({ sprint_id: id })} />
    ),
  },
  milestone: {
    name: "Milestone",
    order: (item, { project }) => placeIn(project.milestones, item.milestone_id),
    show: (item, { project }) => nameIn(project.milestones, item.milestone_id),
    edit: (item, { project }, save) => (
      <IdCell value={item.milestone_id} options={milestonesFor(project.milestones, item)} none="None" onSave={(id) => save({ milestone_id: id })} />
    ),
  },
  release: {
    name: "Release",
    order: (item, { project }) => placeIn(project.releases, item.release_id),
    show: (item, { project }) => nameIn(project.releases, item.release_id),
    edit: (item, { project }, save) => (
      <IdCell value={item.release_id} options={releasesFor(project.releases, item)} none="None" onSave={(id) => save({ release_id: id })} />
    ),
  },
  module: {
    name: "Module",
    order: (item, { project }) => nameIn(project.modules, item.module_id),
    show: (item, { project }) => nameIn(project.modules, item.module_id),
    edit: (item, { project }, save) => <IdCell value={item.module_id} options={project.modules} none="None" onSave={(id) => save({ module_id: id })} />,
  },
  team: {
    name: "Team",
    order: (item, { project }) => nameIn(project.teams, item.team_id),
    show: (item, { project }) => nameIn(project.teams, item.team_id),
    edit: (item, { project }, save) => <IdCell value={item.team_id} options={project.teams} onSave={(id) => save({ team_id: id! })} />,
  },
  parent: {
    name: "Parent",
    order: (item, { byId }) => byId.get(item.parent_id!)?.title ?? null,
    show: (item, { byId }) => byId.get(item.parent_id!)?.title,
    edit: (item, { items }, save) => (
      <IdCell value={item.parent_id} options={parentsFor(items, [item])} none="None" onSave={(id) => save({ parent_id: id })} />
    ),
  },
  labels: {
    name: "Labels",
    order: (item, { project }) => labelsOf(item, project).map((label) => label.name).join(", ") || null,
    show: (item, { project }) =>
      labelsOf(item, project).map((label) => (
        <span key={label.id} className="label">
          <span className="dot" style={{ background: label.colour }} /> {label.name}
        </span>
      )),
    edit: (item, { project }, save) => <LabelCell item={item} project={project} onSave={(label_ids) => save({ label_ids })} />,
  },
  points: {
    name: "Points",
    isNumber: true,
    order: (item) => item.points,
    show: (item) => item.points,
    edit: (item, _, save) => <TypedCell type="number" value={String(item.points ?? "")} onSave={(text) => save({ points: text === "" ? null : Number(text) })} />,
  },
  hours: {
    name: "Hours",
    isNumber: true,
    order: (item) => item.hours,
    show: (item) => item.hours,
    edit: (item, _, save) => <TypedCell type="number" value={String(item.hours ?? "")} onSave={(text) => save({ hours: text === "" ? null : Number(text) })} />,
  },
  votes: {
    name: "Votes",
    isNumber: true,
    order: (item) => item.votes || null,
    show: (item) => item.votes || null,
  },
  hours_spent: {
    name: "Hours recorded",
    isNumber: true,
    order: (item) => item.hours_spent || null,
    show: (item) => item.hours_spent || null,
  },
  checks: {
    name: "Ticked off",
    isNumber: true,
    order: (item) => (item.checks ? item.checks_done / item.checks : null),
    show: (item) => <TickedOff item={item} />,
  },
  skill: {
    name: "Skill needed",
    order: (item, { skills }) => nameIn(skills, item.skill_id),
    show: (item, { skills }) => nameIn(skills, item.skill_id),
    edit: (item, { skills }, save) => <IdCell value={item.skill_id} options={skills} none="Any" onSave={(id) => save({ skill_id: id })} />,
  },
  start_date: {
    name: "Starts",
    order: (item) => item.start_date,
    show: (item) => item.start_date && formatDate(item.start_date),
    edit: (item, _, save) => <TypedCell type="date" value={item.start_date ?? ""} onSave={(day) => save({ start_date: day || null })} />,
  },
  due_date: {
    name: "Due",
    order: (item) => item.due_date,
    show: (item, { project }) => {
      const category = project.states.find((state) => state.id === item.state_id)?.category ?? "";
      const isLate = item.due_date !== null && item.due_date < today() && !["done", "cancelled"].includes(category);
      return item.due_date && <span className={isLate ? "overdue" : ""}>{formatDate(item.due_date)}</span>;
    },
    edit: (item, _, save) => <TypedCell type="date" value={item.due_date ?? ""} onSave={(day) => save({ due_date: day || null })} />,
  },
  created_at: { name: "Created", order: (item) => item.created_at, show: (item) => formatDate(item.created_at) },
  updated_at: { name: "Updated", order: (item) => item.updated_at, show: (item) => formatDate(item.updated_at) },
} satisfies Record<string, Column>;

/** The column for one of the project's own fields. */
function ownColumn(field: OwnField): Column {
  const { name, kind, options } = field;
  const valueOf = (item: Item): FieldValue | null => item.field_values[field.id] ?? null;
  const put = (save: Save) => (value: FieldValue | boolean | null) => save({ field_values: { [field.id]: value } });
  switch (kind) {
    case "text":
      return {
        name,
        order: valueOf,
        show: valueOf,
        edit: (item, _, save) => <TypedCell type="text" value={String(valueOf(item) ?? "")} maxLength={500} onSave={put(save)} />,
      };
    case "number":
      return {
        name,
        isNumber: true,
        order: valueOf,
        show: valueOf,
        edit: (item, _, save) => (
          <TypedCell type="number" canBeNegative value={String(valueOf(item) ?? "")} onSave={(text) => put(save)(text === "" ? null : Number(text))} />
        ),
      };
    case "date":
      return {
        name,
        order: valueOf,
        show: (item) => valueOf(item) && formatDate(String(valueOf(item))),
        edit: (item, _, save) => <TypedCell type="date" value={String(valueOf(item) ?? "")} onSave={put(save)} />,
      };
    case "choice":
      return {
        name,
        order: (item) => placeIn(options, valueOf(item) as number | null),
        show: (item) => nameIn(options, valueOf(item) as number | null),
        edit: (item, _, save) => <IdCell value={valueOf(item) as number | null} options={options} none="None" onSave={put(save)} />,
      };
    case "checkbox":
      return {
        name,
        order: valueOf,
        show: (item) => valueOf(item) && "Yes",
        edit: (item, _, save) => (
          <WordCell
            value={valueOf(item) ? "yes" : ""}
            options={[
              ["", "No"],
              ["yes", "Yes"],
            ]}
            onSave={(value) => put(save)(value === "yes")}
          />
        ),
      };
  }
}

/** Every column a project can have, by the name that layouts remember it by. */
export const columnsOf = (project: Project): Record<string, Column> => ({
  ...COLUMNS,
  ...Object.fromEntries(project.fields.map((field) => [`field:${field.id}`, ownColumn(field)])),
});

const labelsOf = (item: Item, project: Project) => project.labels.filter((label) => item.label_ids.includes(label.id));

interface Layout {
  columns: string[];
  /** Nothing means the order of the backlog. */
  sort: { by: string; isDown: boolean } | null;
}

const FIRST_LAYOUT: Layout = {
  columns: ["title", "type", "state", "assignee", "priority", "sprint", "points", "due_date"],
  sort: null,
};

/** Remembers each person's columns and sorting for a project, in this browser. */
function useLayout(storageName: string, all: string[]) {
  const [layout, setLayout] = useState<Layout>(() => {
    const saved = JSON.parse(localStorage.getItem(storageName) ?? "null") as Layout | null;
    return saved ?? FIRST_LAYOUT;
  });
  // A different version may have had different columns, and people can delete fields.
  const isKnown = layout.sort && (layout.sort.by === "key" || all.includes(layout.sort.by));
  const known: Layout = { columns: all.filter((name) => layout.columns.includes(name)), sort: isKnown ? layout.sort : null };
  return [
    known,
    (next: Layout) => {
      localStorage.setItem(storageName, JSON.stringify(next));
      setLayout(next);
    },
  ] as const;
}

function sorted(items: Item[], { sort }: Layout, all: Record<string, Column>, around: Surroundings): Item[] {
  if (!sort) return items;
  const { by } = sort;
  const values = new Map(items.map((item) => [item, by === "key" ? item.id : all[by]!.order(item, around)]));
  const direction = sort.isDown ? -1 : 1;
  return items.toSorted((first, second) => {
    const [a, b] = [values.get(first)!, values.get(second)!];
    if (a === null || b === null) return Number(a === null) - Number(b === null);
    if (typeof a === "number" && typeof b === "number") return (a - b) * direction;
    return String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: "base" }) * direction;
  });
}

export function TableView() {
  const { project, items, account, canEdit, save } = useProject();
  const { bar, visible, skills } = useFilters();
  const all = columnsOf(project);
  const [layout, setLayout] = useLayout(`table ${account.id} ${project.key}`, Object.keys(all));
  const [limit, setLimit] = useState(ROWS_AT_ONCE);
  /** The cell being changed, as its work item and column. */
  const [editing, setEditing] = useState<string | null>(null);

  const around: Surroundings = { project, items, byId: new Map(items.map((item) => [item.id, item])), skills };
  const rows = sorted(visible, layout, all, around);
  const drawn = rows.slice(0, limit);
  const { chosen, choose, chooseAll, chosenBar } = useChosen(drawn, skills);

  // Leave out columns that this project has nothing to put in.
  const offered = Object.keys(all).filter((name) => {
    if (name === "team") return project.teams.length > 1;
    if (name === "labels") return project.labels.length > 0;
    return name !== "skill" || skills.length > 0;
  });
  const columns = offered.filter((name) => layout.columns.includes(name));

  function sortBy(by: string) {
    const { sort } = layout;
    // Up, then down, then back to the order of the backlog.
    const next = sort?.by !== by ? { by, isDown: false } : sort.isDown ? null : { by, isDown: true };
    setLayout({ ...layout, sort: next });
  }

  const heading = (by: string, name: string, isNumber = false) => {
    const isSorted = layout.sort?.by === by;
    return (
      <th key={by} className={isNumber ? "number" : ""} aria-sort={isSorted ? (layout.sort!.isDown ? "descending" : "ascending") : undefined}>
        <button className="quiet" onClick={() => sortBy(by)}>
          {name} {isSorted && <span aria-hidden="true">{layout.sort!.isDown ? "↓" : "↑"}</span>}
        </button>
      </th>
    );
  };

  return (
    <div className="table-page">
      <div className="toolbar">
        {bar}
        <Popover label="Columns">
          {() => (
            <ul>
              {offered
                .filter((name) => name !== "title")
                .map((name) => (
                  <li key={name}>
                    <label className="check">
                      <input
                        type="checkbox"
                        checked={layout.columns.includes(name)}
                        onChange={(event) =>
                          setLayout({
                            ...layout,
                            columns: event.target.checked ? [...layout.columns, name] : layout.columns.filter((other) => other !== name),
                          })
                        }
                      />
                      {all[name]!.name}
                    </label>
                  </li>
                ))}
            </ul>
          )}
        </Popover>
        <ExportMenu items={rows} />
        {canEdit && <ImportButton />}
      </div>
      <div className="table-scroll work-table" onKeyDown={moveWithArrows}>
        <table aria-label="Work items">
          <thead>
            <tr>
              {canEdit && (
                <th className="tick-cell">
                  <input
                    type="checkbox"
                    aria-label="Tick every row shown"
                    checked={drawn.length > 0 && chosen.size === drawn.length}
                    ref={(box) => {
                      if (box) box.indeterminate = chosen.size > 0 && chosen.size < drawn.length;
                    }}
                    onChange={(event) => chooseAll(event.target.checked)}
                  />
                </th>
              )}
              {heading("key", "Number")}
              {columns.map((name) => heading(name, all[name]!.name, all[name]!.isNumber))}
            </tr>
          </thead>
          <tbody>
            {drawn.map((item) => (
              <tr key={item.id} className={chosen.has(item.id) ? "chosen" : ""}>
                {canEdit && (
                  <td className="tick-cell">
                    <Tick item={item} isChosen={chosen.has(item.id)} choose={choose} />
                  </td>
                )}
                <td>
                  <Link className="key" href={withItem(item.key)}>
                    {item.key}
                  </Link>{" "}
                  {item.is_private && <Lock />}
                </td>
                {columns.map((name) => (
                  <Cell
                    key={name}
                    item={item}
                    column={all[name]!}
                    className={`column-${name}`}
                    around={around}
                    isEditing={editing === `${item.id} ${name}`}
                    onEdit={canEdit ? (isOpen) => setEditing(isOpen ? `${item.id} ${name}` : null) : undefined}
                    onSave={(changes) => void save(item, changes)}
                  />
                ))}
              </tr>
            ))}
          </tbody>
        </table>
        {rows.length === 0 && <p className="muted">{items.length === 0 ? "There is no work yet. Add some in the backlog." : "Nothing matches."}</p>}
        {rows.length > drawn.length && (
          <p className="muted">
            Showing {drawn.length} of {rows.length}. <button onClick={() => setLimit(limit + ROWS_AT_ONCE)}>Show more</button>
          </p>
        )}
      </div>
      {chosenBar}
    </div>
  );
}

function Cell(props: {
  item: Item;
  column: Column;
  className: string;
  around: Surroundings;
  isEditing: boolean;
  /** Opens or closes the cell. Missing for people who can only look. */
  onEdit?: (isOpen: boolean) => void;
  onSave: Save;
}) {
  const { item, column, around, onEdit } = props;
  const cell = useRef<HTMLTableCellElement>(null);
  const className = `${props.className} ${column.isNumber ? "number" : ""}`;
  const shown = column.show(item, around);
  if (!onEdit || !column.edit) return <td className={className}>{shown}</td>;

  /** Enter and Escape close the cell and go back to its button, ready for the arrow keys. */
  function closeOnKey(event: KeyboardEvent) {
    if (event.key !== "Enter" && event.key !== "Escape") return;
    event.preventDefault();
    // Escape should leave a work item that is open beside the table alone.
    event.stopPropagation();
    const control = event.target as HTMLElement;
    if (event.key === "Escape") control.dataset.cancelled = "true";
    control.blur();
    requestAnimationFrame(() => cell.current?.querySelector("button")?.focus());
  }

  return (
    <td ref={cell} className={className}>
      {props.isEditing ? (
        <div
          className="cell-editor"
          onKeyDown={closeOnKey}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget)) onEdit(false);
          }}
        >
          {column.edit(item, around, props.onSave)}
        </div>
      ) : (
        <button className="cell" onClick={() => onEdit(true)}>
          <span className="unseen">{`${column.name} of ${item.key}: `}</span>
          {shown}
        </button>
      )}
    </td>
  );
}

/** Moves between cells with the arrow keys, as in a spreadsheet. */
function moveWithArrows(event: KeyboardEvent) {
  const step = { ArrowLeft: [0, -1], ArrowRight: [0, 1], ArrowUp: [-1, 0], ArrowDown: [1, 0] }[event.key];
  const button = event.target as HTMLElement;
  if (!step || !button.matches("button.cell")) return;
  event.preventDefault();
  const from = button.closest("td")!;
  const row = from.closest("tr")!;
  const rows = row.closest("tbody")!.rows;
  const next = rows[row.sectionRowIndex + step[0]!]?.cells[from.cellIndex + step[1]!];
  next?.querySelector<HTMLElement>("button.cell")?.focus();
}

// The controls inside a cell. Each opens ready to use. Typed ones save when someone moves on, unless they pressed Escape.

function TypedCell(props: {
  type: "text" | "number" | "date";
  value: string;
  maxLength?: number;
  canBeNegative?: boolean;
  onSave: (text: string) => void;
}) {
  return (
    <input
      autoFocus
      type={props.type}
      aria-label="New value"
      min={props.type === "number" && !props.canBeNegative ? 0 : undefined}
      step={props.type === "number" ? "any" : undefined}
      maxLength={props.maxLength}
      defaultValue={props.value}
      onFocus={(event) => props.type !== "date" && event.target.select()}
      onBlur={({ target }: FocusEvent<HTMLInputElement>) => {
        // A half-typed number or date reads as empty, which mustn't wipe what was there.
        if (!target.dataset.cancelled && !target.validity.badInput && target.value !== props.value) props.onSave(target.value);
      }}
    />
  );
}

function ListCell({ value, onSave, children }: { value: string; onSave: (value: string) => void; children: ReactNode }) {
  const select = useRef<HTMLSelectElement>(null);
  useEffect(() => {
    try {
      select.current?.showPicker();
    } catch {
      // Some browsers only open the list when it is clicked.
    }
  }, []);
  return (
    <select
      ref={select}
      autoFocus
      aria-label="New value"
      defaultValue={value}
      onChange={(event) => {
        const { target } = event;
        onSave(target.value);
        const cell = target.closest("td");
        target.blur();
        requestAnimationFrame(() => cell?.querySelector("button")?.focus());
      }}
    >
      {children}
    </select>
  );
}

function IdCell(props: { value: number | null; options: Named[]; none?: string; onSave: (id: number | null) => void }) {
  return (
    <ListCell value={String(props.value ?? "")} onSave={(value) => props.onSave(value ? Number(value) : null)}>
      {props.none && <option value="">{props.none}</option>}
      {props.options.map((option) => (
        <option key={option.id} value={option.id}>
          {option.name}
        </option>
      ))}
    </ListCell>
  );
}

function WordCell(props: { value: string; options: [string, string][]; onSave: (value: string) => void }) {
  return (
    <ListCell value={props.value} onSave={props.onSave}>
      {props.options.map(([value, name]) => (
        <option key={value} value={value}>
          {name}
        </option>
      ))}
    </ListCell>
  );
}

function LabelCell({ item, project, onSave }: { item: Item; project: Project; onSave: (ids: number[]) => void }) {
  const [ids, setIds] = useState(item.label_ids);
  return (
    // It can be focused so that clicking a label doesn't count as moving on.
    <div
      className="popover-panel"
      tabIndex={-1}
      onBlur={(event) => {
        if (event.currentTarget.contains(event.relatedTarget) || event.target.dataset.cancelled) return;
        if (ids.length !== item.label_ids.length || ids.some((id) => !item.label_ids.includes(id))) onSave(ids);
      }}
    >
      {project.labels.map((label, index) => (
        <label key={label.id} className="check">
          <input
            type="checkbox"
            autoFocus={index === 0}
            checked={ids.includes(label.id)}
            onChange={(event) => setIds(event.target.checked ? [...ids, label.id] : ids.filter((id) => id !== label.id))}
          />
          <span className="dot" style={{ background: label.colour }} /> {label.name}
        </label>
      ))}
    </div>
  );
}
