// What a work item's fields can be set to, for the panel, the table and changes to several at once.

import type { Item, ItemType, Named, OwnField, Project, TemplateSummary } from "./api";
import { sprintName } from "./sprints";
import { TYPE_NAMES, type TypeLook } from "./type-icons";

/** Which types can hold which: an epic holds everything below it, and so on. */
const LEVEL: Record<ItemType, number> = { epic: 0, feature: 1, story: 2, bug: 2, task: 3 };

/** A built-in type of work, or one of the project's own. */
export interface TypeOption extends TypeLook {
  /** What lists and filters call it: a word such as "bug", or the id of one of the project's own. */
  key: string;
  name: string;
  level: number;
  work_type_id: number | null;
}

/** Every type of work in a project, from the largest to the smallest. */
export function typesIn(project: Pick<Project, "types">): TypeOption[] {
  const builtIn = (Object.keys(TYPE_NAMES) as ItemType[]).map((type) => ({ key: type, name: TYPE_NAMES[type], type, work_type_id: null }));
  const own = project.types.map(({ id, name, base, icon, colour }) => ({
    key: String(id),
    name,
    type: base,
    work_type_id: id,
    type_name: name,
    type_icon: icon,
    type_colour: colour,
  }));
  // Sorting keeps the order within a level, so the built-in types come first.
  return [...builtIn, ...own].map((option) => ({ ...option, level: LEVEL[option.type] })).sort((a, b) => a.level - b.level);
}

type HasType = Pick<Item, "type" | "work_type_id">;

/** The `key` of a work item's type. */
export const typeKey = ({ type, work_type_id }: HasType) => String(work_type_id ?? type);

export function typeOf(item: HasType, project: Pick<Project, "types">): TypeOption {
  const types = typesIn(project);
  return types.find((option) => option.key === typeKey(item)) ?? types.find((option) => option.key === item.type)!;
}

/** What to save to give something this type. */
export const typeChanges = ({ type, work_type_id }: TypeOption) => ({ type, work_type_id });

/** What new work starts as: a type, or a template, which has a type and fills in more. */
export interface Start extends TypeOption {
  template?: TemplateSummary;
}

/** Every type of work in a project, and then its templates. */
export const startsIn = (project: Project): Start[] => [
  ...typesIn(project),
  ...project.templates.map((template) => ({ ...typeOf(template, project), key: `template ${template.id}`, name: template.name, template })),
];

/** What to save to make new work start this way. */
export const startChanges = (start: Start) => (start.template ? { template_id: start.template.id } : typeChanges(start));

/** What to put in the title box, ready for someone to finish. */
export const startOfTitle = ({ template }: Start) => (template?.title ? `${template.title} ` : "");

/** Epics and features group other work, and stay open for a long time. */
export const isLarge = ({ type }: Pick<Item, "type">) => type === "epic" || type === "feature";

/** A project's own fields that matter for a work item: the ones for its type, and any others that have something in. */
export const fieldsFor = (item: Item, project: Project): OwnField[] =>
  project.fields.filter((field) => field.shown_on.length === 0 || field.shown_on.includes(typeKey(item)) || field.id in item.field_values);

/** People who can be given work, and whoever has it now. */
export const assignableTo = (project: Project, item?: Item) =>
  project.members.filter((member) => (member.role !== "viewer" && member.is_active) || member.id === item?.assignee_id);

/** Sprints that haven't finished, and the one it's in now. */
export const sprintsFor = (project: Project, item?: Item): Named[] =>
  project.sprints
    .filter((sprint) => sprint.status !== "completed" || sprint.id === item?.sprint_id)
    .map((sprint) => ({ id: sprint.id, name: sprintName(sprint, project) }));

/** Work that could hold every one of the children. */
export const parentsFor = (items: Item[], children: Item[]): Named[] =>
  items
    .filter((parent) => children.every((child) => LEVEL[parent.type] < LEVEL[child.type]))
    .map((parent) => ({ id: parent.id, name: `${parent.key} ${parent.title}` }));
