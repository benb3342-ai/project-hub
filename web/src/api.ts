// The shapes the server sends, and the one function that talks to it.

import type { Filters } from "./filter-rules";

export type Role = "admin" | "member" | "viewer";
export type Category = "backlog" | "todo" | "in_progress" | "done" | "cancelled";
export type ItemType = "epic" | "feature" | "story" | "bug" | "task";
export type Priority = "urgent" | "high" | "medium" | "low" | "none";

export interface Account {
  id: number;
  name: string;
  email: string;
  is_admin: boolean;
  is_active: boolean;
  /** Only sent to administrators, in the list of people. */
  skill_ids?: number[];
}

export interface Named {
  id: number;
  name: string;
}

export interface State extends Named {
  category: Category;
  /** How much work the column should hold at once, leaving out epics and features. */
  wip_limit: number | null;
}

export interface Label extends Named {
  colour: string;
}

/** A type of work that the project added. `base` is the built-in type it works like. */
export interface WorkType extends Named {
  base: Exclude<ItemType, "bug">;
  icon: string;
  colour: string;
}

export type FieldKind = "text" | "number" | "date" | "choice" | "checkbox";

/** A field that the project added. */
export interface OwnField extends Named {
  kind: FieldKind;
  /** The types of work that show it, by their `key` in choices.ts. None means all of them. */
  shown_on: string[];
  options: Named[];
}

/** Text, a number, a day, the id of an option, or 1 for a ticked box. */
export type FieldValue = string | number;

export interface Team extends Named {
  member_ids: number[];
}

export interface Member extends Named {
  role: Role;
  is_active: boolean;
  skill_ids: number[];
}

/** Rates are in hundredths, such as pence. Only administrators are sent them. */
export interface Skill extends Named {
  hourly_rate?: number | null;
  day_rate?: number | null;
}

export interface LinkedItem {
  id: number;
  key: string;
  title: string;
  type: ItemType;
  work_type_id: number | null;
  start_date: string | null;
  due_date: string | null;
  state_name: string;
}

export interface GitLink {
  kind: "commit" | "branch" | "pull";
  /** The commit's hash, the branch's name or the pull request's number. */
  ref: string;
  title: string;
  author: string;
  status: "open" | "draft" | "merged" | "closed" | null;
  happened_at: string | null;
  repository: string;
  url: string;
}

export interface TimeEntry {
  id: number;
  user_id: number;
  user_name: string;
  day: string;
  hours: number;
  note: string;
}

export interface Sprint extends Named {
  team_id: number;
  goal: string;
  start_date: string | null;
  end_date: string | null;
  status: "planned" | "active" | "completed";
  /** The Planning Interval it's part of, if any, and which step of it, counting from 1. */
  interval_id: number | null;
  iteration: number | null;
  /** How many points the team expects to manage. */
  capacity: number | null;
}

/** A run of sprints that every team works through together. */
export interface Interval extends Named {
  start_date: string;
  end_date: string;
  steps: { iteration: number; name: string; start_date: string; end_date: string }[];
}

export interface Milestone extends Named {
  date: string;
  is_reached: boolean;
}

export interface Dependency {
  item_id: number;
  waits_for_id: number;
}

export interface ProjectSummary extends Named {
  key: string;
  description: string;
}

/** A set of filters kept under a name. The server sends the person's own, and any that are shared. */
export interface SavedView extends Named {
  filters: Filters;
  is_shared: boolean;
  user_id: number;
  user_name: string;
}

export interface Project extends ProjectSummary {
  role: Role;
  /** Hours for each day of the week, Monday first. */
  working_hours: number[];
  states: State[];
  labels: Label[];
  teams: Team[];
  members: Member[];
  sprints: Sprint[];
  /** Whether to show the screens for planning across several teams. */
  is_safe_on: boolean;
  intervals: Interval[];
  views: SavedView[];
  types: WorkType[];
  fields: OwnField[];
}

export interface Item {
  id: number;
  key: string;
  /** For one of the project's own types, this is the built-in type it works like. */
  type: ItemType;
  work_type_id: number | null;
  title: string;
  priority: Priority;
  points: number | null;
  hours: number | null;
  hours_spent: number;
  start_date: string | null;
  due_date: string | null;
  state_id: number;
  team_id: number;
  sprint_id: number | null;
  parent_id: number | null;
  assignee_id: number | null;
  skill_id: number | null;
  label_ids: number[];
  /** What is in the project's own fields, by their ids. Empty ones are left out. */
  field_values: Record<string, FieldValue>;
  created_at: string;
  updated_at: string;
}

export interface Activity {
  id: number;
  user_name: string;
  field: string;
  old_value: string | null;
  new_value: string | null;
  created_at: string;
}

export interface Comment {
  id: number;
  user_id: number;
  user_name: string;
  body: string;
  created_at: string;
  edited_at: string | null;
}

export interface Attachment extends Named {
  user_id: number;
  user_name: string;
  size: number;
  created_at: string;
}

export interface FullItem extends Item {
  interval_id: number | null;
  business_value: number | null;
  time_criticality: number | null;
  risk_reduction: number | null;
  job_size: number | null;
  description: string;
  created_by_name: string;
  comments: Comment[];
  attachments: Attachment[];
  activity: Activity[];
  waits_for: LinkedItem[];
  blocks: LinkedItem[];
  time: TimeEntry[];
  pages: { id: number; title: string }[];
  git: GitLink[];
  followers: Named[];
  /** Whether the person's inbox has something new about it. */
  is_unread: boolean;
}

export type ItemChanges = Partial<Omit<FullItem, "field_values" | "id" | "key" | "comments" | "attachments" | "activity" | "waits_for" | "blocks" | "time" | "pages" | "git" | "followers" | "is_unread">> & {
  /** Only the fields to change. Null empties one. */
  field_values?: Record<string, FieldValue | boolean | null>;
};

export interface Burndown {
  start_date: string | null;
  end_date: string | null;
  status: Sprint["status"];
  today: string;
  days: { day: string; total_items: number; done_items: number; total_points: number; done_points: number }[];
}

export class ApiError extends Error {
  constructor(
    message: string,
    readonly status: number,
  ) {
    super(message);
  }
}

type Method = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

/** Sends a request, and explains what went wrong if it fails. */
async function request(method: Method, path: string, body?: unknown): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      headers: body === undefined || body instanceof File ? {} : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : body instanceof File ? body : JSON.stringify(body),
    });
  } catch {
    throw new ApiError("Project Hub can't be reached. Check your connection and try again.", 0);
  }
  if (!response.ok) {
    const result = await response.json().catch(() => null);
    if (response.status === 401 && path !== "/login") window.dispatchEvent(new Event("signed-out"));
    throw new ApiError(result?.error ?? `The request failed (${response.status}).`, response.status);
  }
  return response;
}

/** Calls the server. A `File` is sent as it is; anything else is sent as JSON. */
export async function api<T = unknown>(method: Method, path: string, body?: unknown): Promise<T> {
  const response = await request(method, path, body);
  return (await response.json().catch(() => null)) as T;
}

/** Asks the server to make a file, and saves it under a name. */
export async function download(path: string, body: unknown, name: string): Promise<void> {
  const file = await (await request("POST", path, body)).blob();
  const link = document.createElement("a");
  link.href = URL.createObjectURL(file);
  link.download = name;
  link.click();
  // The browser needs the address for a moment after the click.
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

export function messageOf(problem: unknown): string {
  return problem instanceof Error ? problem.message : String(problem);
}
