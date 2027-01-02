// What each filter can be set to, and which work items pass. filters.tsx draws the controls.

import type { Account, FieldValue, Item, ItemChanges, Named, OwnField, Priority, Project } from "./api";
import { typeKey, typesIn } from "./choices";
import { sprintName } from "./sprints";
import { PRIORITY_NAMES, formatDate, localDay, today } from "./ui";

type BuiltInField =
  | "state"
  | "type"
  | "assignee"
  | "priority"
  | "label"
  | "sprint"
  | "milestone"
  | "release"
  | "module"
  | "team"
  | "parent"
  | "skill"
  | "start_date"
  | "due_date"
  | "created_at"
  | "updated_at";

/** One of the project's own fields is called "field:" and its id. */
export type FilterField = BuiltInField | `field:${number}`;

export interface Rule {
  field: FilterField;
  /** True to leave out what matches, rather than keep it. */
  is_not: boolean;
  /** Matching any one of these is enough. A rule with none does nothing. */
  values: string[];
}

export interface Filters {
  text: string;
  rules: Rule[];
  /** A typed search, as query.ts reads it. */
  query?: string;
}

/** What a filter needs to know about besides the work item itself. */
export interface Surroundings {
  project: Project;
  items: Item[];
  account: Account;
  skills: Named[];
}

export interface Option {
  value: string;
  name: string;
}

export const NO_FILTERS: Filters = { text: "", rules: [] };

const FIELD_NAMES: Record<BuiltInField, string> = {
  state: "Status",
  type: "Type",
  assignee: "Person",
  priority: "Priority",
  team: "Team",
  label: "Label",
  sprint: "Sprint",
  milestone: "Milestone",
  release: "Release",
  module: "Module",
  parent: "Parent",
  skill: "Skill needed",
  due_date: "Due",
  start_date: "Starts",
  created_at: "Created",
  updated_at: "Updated",
};

/** Every field a project can be filtered by. */
export const filterFields = (project: Project): FilterField[] => [
  // Until a project has releases or modules, a field of its own may well have one of those names.
  ...(Object.keys(FIELD_NAMES) as BuiltInField[]).filter((field) => !((field === "release" && project.releases.length === 0) || (field === "module" && project.modules.length === 0))),
  ...project.fields.map((field) => `field:${field.id}` as const),
];

/** One of the project's own fields, or nothing for a built-in one. */
const ownField = (field: FilterField, project: Project): OwnField | undefined => project.fields.find((own) => field === `field:${own.id}`);

export const fieldName = (field: FilterField, project: Project): string => FIELD_NAMES[field as BuiltInField] ?? ownField(field, project)?.name ?? "";

/** Drops any rules about fields that someone has deleted. Nothing else would show why work is missing. */
export function withoutDeletedFields(filters: Filters, project: Project): Filters {
  const rules = filters.rules.filter((rule) => !rule.field.startsWith("field:") || ownField(rule.field, project));
  return rules.length === filters.rules.length ? filters : { ...filters, rules };
}

const DATE_OPTIONS: Partial<Record<FilterField, Option[]>> = {
  due_date: [
    { value: "overdue", name: "Overdue" },
    { value: "today", name: "Today" },
    { value: "next7", name: "In the next 7 days" },
    { value: "next30", name: "In the next 30 days" },
    { value: "none", name: "No due date" },
  ],
  start_date: [
    { value: "past", name: "Before today" },
    { value: "today", name: "Today" },
    { value: "next7", name: "In the next 7 days" },
    { value: "next30", name: "In the next 30 days" },
    { value: "none", name: "No start date" },
  ],
  created_at: [
    { value: "today", name: "Today" },
    { value: "last7", name: "In the last 7 days" },
    { value: "last30", name: "In the last 30 days" },
  ],
  updated_at: [
    { value: "today", name: "Today" },
    { value: "last7", name: "In the last 7 days" },
    { value: "last30", name: "In the last 30 days" },
  ],
};

export const isDateField = (field: FilterField, project: Project) => field in DATE_OPTIONS || ownField(field, project)?.kind === "date";

/** Dates someone typed are kept as 2027-01-01..2027-01-31, and either end can be left out. */
export const isRange = (value: string) => /^[\d-]*\.\.[\d-]*$/.test(value);

function dayFromNow(count: number): string {
  const date = new Date();
  date.setDate(date.getDate() + count);
  return localDay(date);
}

const named = (list: Named[]): Option[] => list.map(({ id, name }) => ({ value: String(id), name }));

/** What one of the project's own fields can be set to. Text and numbers offer what is already there, kept as "=" and the value. */
function ownOptions(field: OwnField, items: Item[]): Option[] {
  const none = { value: "none", name: "Empty" };
  switch (field.kind) {
    case "choice":
      return [none, ...named(field.options)];
    case "checkbox":
      return [
        { value: "yes", name: "Ticked" },
        { value: "none", name: "Not ticked" },
      ];
    case "date":
      return DATE_OPTIONS.start_date!.map((option) => (option.value === "none" ? none : option));
    default: {
      const values = [...new Set(items.map((item) => item.field_values[field.id]).filter((value) => value !== undefined))];
      const names = values.map(String).sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
      return [none, ...names.map((name) => ({ value: `=${name}`, name }))];
    }
  }
}

/** Everything a filter can be set to, in the order to show it. */
export function optionsFor(field: FilterField, { project, items, skills }: Surroundings): Option[] {
  switch (field) {
    case "state":
      return named(project.states);
    case "type":
      return typesIn(project).map(({ key, name }) => ({ value: key, name }));
    case "priority":
      return Object.entries(PRIORITY_NAMES).map(([value, name]) => ({ value, name }));
    case "assignee":
      return [{ value: "me", name: "Me" }, { value: "none", name: "Unassigned" }, ...named(project.members)];
    case "label":
      return [{ value: "none", name: "No labels" }, ...named(project.labels)];
    case "sprint": {
      const order = { active: 0, planned: 1, completed: 2 };
      const sprints = project.sprints.toSorted((a, b) => order[a.status] - order[b.status] || b.id - a.id);
      return [
        { value: "running", name: "Any running sprint" },
        { value: "none", name: "No sprint" },
        ...sprints.map((sprint) => ({ value: String(sprint.id), name: sprintName(sprint, project) })),
      ];
    }
    case "milestone":
      return [{ value: "none", name: "No milestone" }, ...named(project.milestones)];
    case "release":
      return [{ value: "none", name: "No release" }, ...named(project.releases)];
    case "module":
      return [{ value: "none", name: "No module" }, ...named(project.modules)];
    case "team":
      return named(project.teams);
    case "parent": {
      const parents = new Set(items.map((item) => item.parent_id));
      return [
        { value: "none", name: "No parent" },
        ...items.filter((item) => parents.has(item.id)).map((item) => ({ value: String(item.id), name: `${item.key} ${item.title}` })),
      ];
    }
    case "skill":
      return [{ value: "none", name: "No skill set" }, ...named(skills)];
    default: {
      const own = ownField(field, project);
      return own ? ownOptions(own, items) : (DATE_OPTIONS[field] ?? []);
    }
  }
}

export function nameOf(value: string, options: Option[]): string {
  if (isRange(value)) {
    const [from, to] = value.split("..").map((day) => day && formatDate(day));
    return from && to ? `${from} to ${to}` : from ? `from ${from}` : `until ${to}`;
  }
  return options.find((option) => option.value === value)?.name ?? (value.startsWith("=") ? value.slice(1) : "something deleted");
}

/** The rules that have something chosen. */
export const activeRules = (filters: Filters) => filters.rules.filter((rule) => rule.values.length > 0);

/** Whether two sets of filters ask for the same thing, however they were put together. */
export function isSame(a: Filters, b: Filters): boolean {
  const summary = (filters: Filters) =>
    JSON.stringify([
      filters.text.trim(),
      filters.query?.trim() ?? "",
      activeRules(filters)
        .map((rule) => [rule.field, rule.is_not, rule.values.toSorted()])
        .sort(),
    ]);
  return summary(a) === summary(b);
}

/** True if the filters ask for this value by name, rather than leaving it out. */
export const asksFor = (filters: Filters, field: FilterField, value?: string) =>
  activeRules(filters).some((rule) => rule.field === field && !rule.is_not && (value === undefined || rule.values.includes(value)));

/** The teams whose sprints and work the filters allow. */
export function teamsShown(filters: Filters, project: Project): number[] {
  const rules = activeRules(filters).filter((rule) => rule.field === "team");
  return project.teams.map((team) => team.id).filter((id) => rules.every((rule) => rule.values.includes(String(id)) !== rule.is_not));
}

/**
 * What to set on new work so that the filters show it, where they ask for something that can be set.
 * The board works out the sprint, team and type itself.
 */
export function fieldsToMatch(filters: Filters, account: Account, project: Project): ItemChanges {
  const fields: ItemChanges = {};
  for (const { field, is_not, values } of activeRules(filters)) {
    // New work starts with nothing set, which is what "none" asks for.
    if (is_not || values.includes("none")) continue;
    const value = values[0]!;
    if (field === "assignee") fields.assignee_id = value === "me" ? account.id : Number(value);
    if (field === "priority") fields.priority = value as Priority;
    if (field === "label") fields.label_ids = [Number(value)];
    if (field === "parent") fields.parent_id = Number(value);
    if (field === "milestone") fields.milestone_id = Number(value);
    if (field === "release") fields.release_id = Number(value);
    if (field === "module") fields.module_id = Number(value);
    if (field === "skill") fields.skill_id = Number(value);
    const own = ownField(field, project);
    if (own && own.kind !== "date") {
      const typed = value.slice(1);
      const stored = { text: typed, number: Number(typed), choice: Number(value), checkbox: true }[own.kind];
      fields.field_values = { ...fields.field_values, [own.id]: stored };
    }
  }
  return fields;
}

/** Returns a function that says whether a work item passes every rule. */
export function itemFilter(filters: Filters, { project, items, account }: Surroundings): (item: Item) => boolean {
  const rules = activeRules(filters);
  const byId = new Map(items.map((item) => [item.id, item]));
  const states = new Map(project.states.map((state) => [state.id, state.category]));
  const running = new Set(project.sprints.filter((sprint) => sprint.status === "active").map((sprint) => sprint.id));
  const idOrNone = (id: number | null) => String(id ?? "none");

  function isIn(day: string | null, value: string, item: Item): boolean {
    if (day === null) return value === "none";
    if (isRange(value)) {
      const [from, to] = value.split("..");
      return (!from || day >= from) && (!to || day <= to);
    }
    const now = today();
    switch (value) {
      case "today":
        return day === now;
      case "past":
        return day < now;
      case "overdue":
        return day < now && !["done", "cancelled"].includes(states.get(item.state_id) ?? "");
      case "next7":
        return day >= now && day <= dayFromNow(7);
      case "next30":
        return day >= now && day <= dayFromNow(30);
      case "last7":
        return day >= dayFromNow(-7);
      case "last30":
        return day >= dayFromNow(-30);
      default:
        return false;
    }
  }

  /** Whether an epic, feature or story has this work somewhere beneath it. */
  function isUnder(item: Item, parent: string): boolean {
    for (let id = item.parent_id; id !== null; id = byId.get(id)?.parent_id ?? null) {
      if (String(id) === parent) return true;
    }
    return false;
  }

  function ownMatches(own: OwnField, found: FieldValue | undefined, value: string, item: Item): boolean {
    if (found === undefined) return value === "none";
    if (own.kind === "date") return isIn(String(found), value, item);
    if (own.kind === "checkbox") return value === "yes";
    return value === (own.kind === "choice" ? String(found) : `=${found}`);
  }

  function matches(item: Item, field: FilterField, value: string): boolean {
    switch (field) {
      case "state":
        return String(item.state_id) === value;
      case "type":
        return typeKey(item) === value;
      case "priority":
        return item.priority === value;
      case "team":
        return String(item.team_id) === value;
      case "assignee":
        if (value === "none") return item.assignee_id === null && item.helper_ids.length === 0;
        return [item.assignee_id, ...item.helper_ids].includes(value === "me" ? account.id : Number(value));
      case "label":
        return value === "none" ? item.label_ids.length === 0 : item.label_ids.includes(Number(value));
      case "sprint":
        return value === "running" ? item.sprint_id !== null && running.has(item.sprint_id) : idOrNone(item.sprint_id) === value;
      case "milestone":
        return idOrNone(item.milestone_id) === value;
      case "release":
        return idOrNone(item.release_id) === value;
      case "module":
        return idOrNone(item.module_id) === value;
      case "parent":
        return value === "none" ? item.parent_id === null : isUnder(item, value);
      case "skill":
        return idOrNone(item.skill_id) === value;
      case "start_date":
      case "due_date":
        return isIn(item[field], value, item);
      case "created_at":
      case "updated_at":
        return isIn(localDay(new Date(item[field])), value, item);
      default: {
        const own = ownField(field, project);
        return own !== undefined && ownMatches(own, item.field_values[own.id], value, item);
      }
    }
  }

  return (item) => rules.every((rule) => rule.values.some((value) => matches(item, rule.field, value)) !== rule.is_not);
}
