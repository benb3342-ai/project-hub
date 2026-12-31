// What a work item's fields can be set to, for the panel, the table and changes to several at once.

import type { Item, ItemType, Named, Project } from "./api";
import { sprintName } from "./sprints";

/** Which types can hold which: an epic holds everything below it, and so on. */
export const LEVEL: Record<ItemType, number> = { epic: 0, feature: 1, story: 2, bug: 2, task: 3 };

/** Epics and features group other work, and stay open for a long time. */
export const isLarge = (item: Item) => item.type === "epic" || item.type === "feature";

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
