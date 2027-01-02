// The shapes the server sends, and the one function that talks to it.

import type { Filters } from "./filter-rules";

import type { TypeLook } from "./type-icons";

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
  is_two_step_on: boolean;
  /** Signs in with their company account. */
  is_from_directory: boolean;
  /** Has a password kept here. Administrators can have both. */
  is_password_here: boolean;
  /** Was in the company directory, and no longer is. */
  is_gone: boolean;
  /** Only sent about yourself: what you get by email, and whether any emails are sent. */
  email_news?: "none" | "mine" | "all";
  is_mail_on?: boolean;
  /** Only sent to administrators, in the list of people. */
  skill_ids?: number[];
  /** Whoever approves their time each week. */
  approver_id?: number | null;
}

export interface Named {
  id: number;
  name: string;
}

export interface State extends Named {
  category: Category;
  /** How much work the column should hold at once, leaving out epics and features. */
  wip_limit: number | null;
  /** What must be true before work leaves the column, one thing on each line. */
  definition_of_done: string;
  /** The columns that work can come here from. Null means any. */
  comes_from: number[] | null;
  /** Who can move work here, as well as project admins. Null means anyone who can change work. */
  movers: number[] | null;
  /** What must be filled in before work comes here. moves.tsx names them. */
  needs: string[];
}

/** One of a request form's own questions. */
export interface Question {
  text: string;
  is_needed: boolean;
}

export interface RequestForm {
  is_open: boolean;
  /** Whether it works without an account. */
  is_public: boolean;
  /** The last part of its address. Null until it is first saved. */
  token: string | null;
  intro: string;
  questions: Question[];
}

type RequestStatus = "waiting" | "accepted" | "declined";

/** Work that someone outside the project asked for. */
export interface Request {
  id: number;
  title: string;
  details: string;
  answers: { question: string; answer: string }[];
  needed_by: string | null;
  name: string;
  contact: string;
  created_at: string;
  status: RequestStatus;
  reason: string;
  decided_by_name: string | null;
  item_key: string | null;
}

/** What whoever asked can see of their request. */
export interface Progress {
  token: string;
  title: string;
  created_at: string;
  status: RequestStatus;
  reason: string;
  project_name: string;
  state_name: string | null;
  category: Category | null;
}

/** Something a new project can start from. */
export interface ProjectTemplate {
  id: string;
  name: string;
  description: string;
  columns: string[];
  pages: number;
  work: number;
  has_dates: boolean;
  /** Left out for the ready-made ones. */
  created_by_name?: string;
  can_delete: boolean;
}

export type RuleEvent = "created" | "moved" | "started_inside" | "finished_inside";

/** Something that Project Hub does by itself when something else happens. */
export interface Rule extends Named {
  event: RuleEvent;
  /** For "moved", the column the work arrives in. */
  state_id: number | null;
  /** The `key` of the type of work it is for, or null for all of them. */
  type: string | null;
  changes: { state_id?: number; assignee_id?: number; priority?: Priority; label_id?: number };
  is_paused: boolean;
  last_used: string | null;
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
  /** How long each new sprint is, if the team's sprints start and finish by themselves. */
  sprint_weeks: number | null;
  member_ids: number[];
}

/** What a team is estimating together. */
export interface PokerRound {
  item_id: number | null;
  /** Until the cards are shown, the only points here are your own. */
  is_shown: boolean;
  /** Points are null for someone who isn't sure, and for a card that is still secret. */
  cards: { user_id: number; user_name: string; points: number | null }[];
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
  overtime_rate?: number | null;
  /** Every rate it has had or will have, earliest first. The first has always applied, so its day is empty. */
  rates?: SkillRate[];
}

export interface SkillRate {
  starts_on: string;
  hourly_rate: number | null;
  day_rate: number | null;
  overtime_rate: number | null;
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

export interface WaitingItem extends LinkedItem {
  timing: Timing;
  gap: number;
}

/** A list of things to do, or the criteria that finished work must meet. */
export type ListName = "checklist" | "criteria";

export interface ChecklistLine {
  id: number;
  list: ListName;
  text: string;
  is_done: boolean;
}

/** How a work item is linked to another, read from its own side. */
export type LinkKind = "waits_for" | "blocks" | "relates_to" | "duplicates" | "duplicated_by" | "caused_by" | "causes";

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
  /** For open pull requests, how the builds and tests went. Empty if there are none. */
  build: "passed" | "failed" | "running" | null;
  /** Such as the names of what failed. */
  build_detail: string | null;
}

export interface TimeEntry {
  id: number;
  user_id: number;
  user_name: string;
  day: string;
  hours: number;
  note: string;
  is_overtime: boolean;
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

/** What goes out together, and when. */
export interface Release extends Named {
  /** When it is meant to go out. */
  date: string | null;
  /** When it did. */
  released_on: string | null;
}

/** A part that the product is made of. */
export interface Module extends Named {
  description: string;
  lead_id: number | null;
  lead_name: string | null;
}

/** How much of the work linked to something is done, in every project. */
export interface LinkedProgress {
  total: number;
  done: number;
  start_date: string | null;
  due_date: string | null;
}

/** A number that says whether a goal is being reached. */
export interface GoalMeasure {
  id?: number;
  name: string;
  start: number;
  target: number;
  current: number;
  unit: string;
}

export interface Goal extends Named {
  description: string;
  owner_id: number;
  owner_name: string;
  due_date: string | null;
  status: "open" | "met" | "missed";
  /** Whether the person can change it. */
  is_mine: boolean;
  measures: GoalMeasure[];
  work: LinkedProgress;
}

/** Something larger than an epic, which can span projects. */
export interface Initiative extends Named {
  description: string;
  owner_id: number;
  owner_name: string;
  /** Either can be empty, to take it from the work. */
  start_date: string | null;
  end_date: string | null;
  is_mine: boolean;
  work: LinkedProgress;
}

export interface RoadmapEpic extends TypeLook {
  id: number;
  key: string;
  title: string;
  start_date: string | null;
  due_date: string | null;
  category: Category;
  project_id: number;
  project_name: string;
  initiative_id: number | null;
  work: LinkedProgress;
}

export type RiskResponse = "avoid" | "reduce" | "share" | "accept";
/** What the teams agreed about a risk, in SAFe's words. */
export type Roam = "resolved" | "owned" | "accepted" | "mitigated";

/** Something that might go wrong. */
export interface Risk {
  id: number;
  title: string;
  description: string;
  /** Each from 1 to 5. The score is one times the other. */
  likelihood: number;
  impact: number;
  score: number;
  owner_id: number | null;
  owner_name: string | null;
  response: RiskResponse | null;
  plan: string;
  status: "open" | "happened" | "closed";
  review_date: string | null;
  interval_id: number | null;
  interval_name: string | null;
  roam: Roam | null;
  created_by: string;
  raised_on: string;
  items: (TypeLook & { id: number; key: string; title: string; state_name: string })[];
}

/** As much about a risk as the work it is linked to shows. */
export type ItemRisk = Pick<Risk, "id" | "title" | "score" | "status">;

/** Days when nobody works. Every project has the same ones. */
export interface Holiday extends Named {
  start_date: string;
  end_date: string;
}

/** The dates a plan had when someone saved them. */
export interface Baseline extends Named {
  created_by: number;
  created_by_name: string;
  created_at: string;
}

/** A plan to try out. Nothing in it is real until someone uses it. */
export type WhatIfPlan = Baseline;

/** What a what-if plan changes. Each `slip` is in working days, and null for work that had no dates. */
export interface WhatIf extends Named {
  changes: { item_id: number; start_date: string; due_date: string; slip: number | null }[];
  /** When the unfinished work in the real plan ends. */
  real_end: string | null;
}

/** How a plan differs from a baseline. Each `slip` is in working days, below zero if it is now earlier. */
export interface Comparison {
  id: number;
  /** What has no id has been deleted, or moved to another project. */
  items: {
    item_id: number | null;
    key: string | null;
    title: string;
    start_date: string;
    due_date: string;
    start_now: string | null;
    due_now: string | null;
    slip: number | null;
  }[];
  milestones: { milestone_id: number | null; name: string; date: string; date_now: string | null; slip: number | null }[];
  added: { item_id: number; key: string; title: string }[];
  end: { date: string | null; date_now: string | null; slip: number | null };
}

/** When the plan ends, and how many working days each piece of unfinished work can slip before that moves. */
export interface CriticalPath {
  end: string | null;
  spare: Record<string, number>;
}

/** How one piece of work waits for another: until it has finished, until it has started, or to finish no sooner. */
export type Timing = "finish_start" | "start_start" | "finish_finish";

export interface Dependency {
  item_id: number;
  waits_for_id: number;
  kind: Timing;
  /** How many working days later it must be. Below zero, it can be that many earlier. */
  gap: number;
  /** Whether its dates are too early for what it waits for. */
  is_clash: boolean;
}

/** A project's dated work on the timeline of every project. */
export interface ProjectPlan extends Named {
  key: string;
  items: (Pick<Item, "id" | "key" | "title" | "type" | "work_type_id" | "start_date" | "due_date" | "parent_id"> & { is_finished: boolean })[];
  types: WorkType[];
  milestones: Milestone[];
}

export interface ProjectSummary extends Named {
  key: string;
  description: string;
  role: Role;
  /** Whether it has been put away. It can be read, but nothing in it can change. */
  is_archived: boolean;
}

/** A link on a project's overview. */
export interface ProjectLink {
  id: number;
  title: string;
  address: string;
}

/** What new work starts with. Anything can be left out. */
export type Details = Partial<
  Pick<
    FullItem,
    "title" | "description" | "type" | "work_type_id" | "priority" | "assignee_id" | "skill_id" | "points" | "hours" | "label_ids"
  >
> & {
  state_id?: number | null;
  team_id?: number | null;
  field_values?: Record<string, FieldValue | boolean>;
  checklist?: string[];
  criteria?: string[];
};

export interface Template extends Named {
  details: Details;
}

/** As much about a template as it takes to choose one. */
export interface TemplateSummary extends Named {
  type: ItemType;
  work_type_id: number | null;
  /** What the title of new work starts with, or empty. */
  title: string;
}

/** How often something happens, counted from its first day. */
export interface Repetition {
  every: number;
  /** "weekday" is every so many months on the same weekday, such as the second Tuesday. */
  unit: "day" | "week" | "month" | "weekday";
  start_date: string;
}

/** Work that is created again and again. */
export interface Repeat extends Repetition {
  id: number;
  details: Details;
  /** How many days after it starts each one is due. */
  due_after: number | null;
  is_for_sprint: boolean;
  is_paused: boolean;
  next_date: string;
  /** The last work item it created, if there is one. */
  last_key: string | null;
}

/** A set of filters kept under a name. The server sends the person's own, and any that are shared. */
export interface SavedView extends Named {
  filters: Filters;
  is_shared: boolean;
  user_id: number;
  user_name: string;
}

export type PanelKind = "numbers" | "count" | "list" | "milestones" | "burndown" | "velocity" | "flow" | "times";

/** The choices for a panel. Each kind uses some of them, and has a usual choice for any left out. */
export interface PanelSettings {
  team_id?: number;
  /** How far back a chart goes. */
  days?: number;
  group?: "state" | "person" | "type" | "priority";
  list?: "overdue" | "due_soon" | "blocked" | "mine" | "finished" | "view";
  view_id?: number;
  measure?: Measure;
}

/** Whether to time work from when it was started ("cycle") or asked for ("lead"). */
export type Measure = "cycle" | "lead";

/** A chart or list on the project's dashboard. */
export interface Panel {
  id: number;
  kind: PanelKind;
  /** Empty to use the usual name for what it shows. */
  title: string;
  is_wide: boolean;
  settings: PanelSettings;
}

/** Why a card might need attention, most pressing first. */
export type Concern = "blocked" | "overdue" | "urgent";

export interface Project extends ProjectSummary {
  /** Hours for each day of the week, Monday first. */
  working_hours: number[];
  states: State[];
  labels: Label[];
  teams: Team[];
  members: Member[];
  sprints: Sprint[];
  /** Whether to show the screens for planning across several teams. */
  is_safe_on: boolean;
  /** The names of colours in type-icons.tsx. Null leaves those cards plain. */
  card_colours: Record<Concern, string | null>;
  intervals: Interval[];
  milestones: Milestone[];
  releases: Release[];
  modules: Module[];
  holidays: Holiday[];
  views: SavedView[];
  /** The dashboard, in order. */
  panels: Panel[];
  types: WorkType[];
  fields: OwnField[];
  templates: TemplateSummary[];
  links: ProjectLink[];
  requests_waiting: number;
  /** Whether to show the screen for requests: the form is open, or someone has used it. */
  has_requests: boolean;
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
  /** When it arrived in its column. */
  state_since: string;
  /** Whether it waits for work that is unfinished. */
  is_blocked: boolean;
  team_id: number;
  sprint_id: number | null;
  /** The milestone it is needed for. */
  milestone_id: number | null;
  release_id: number | null;
  module_id: number | null;
  parent_id: number | null;
  assignee_id: number | null;
  /** People working on it besides the assignee. */
  helper_ids: number[];
  /** Whether only some people can see it. */
  is_private: boolean;
  /** How many people have voted for it. */
  votes: number;
  skill_id: number | null;
  label_ids: number[];
  /** How many lines its checklists have, and how many of those are ticked off. */
  checks: number;
  checks_done: number;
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
  /** The comment it replies to. */
  parent_id: number | null;
  reactions: { emoji: string; count: number; names: string; is_mine: boolean }[];
}

export interface Attachment extends Named {
  user_id: number;
  user_name: string;
  size: number;
  created_at: string;
}

export interface FullItem extends Item {
  /** People a private work item is shared with, besides those who can always see it. */
  reader_ids: number[];
  voters: Named[];
  checklist_lines: ChecklistLine[];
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
  waits_for: WaitingItem[];
  blocks: WaitingItem[];
  /** The other kinds of link. */
  links: (LinkedItem & { kind: LinkKind })[];
  /** How often it repeats, if repeating work created it. */
  repeat: Repetition | null;
  time: TimeEntry[];
  /** Wiki pages that mention it, which may be in another project. */
  pages: { id: number; title: string; project_key: string }[];
  risks: ItemRisk[];
  goals: Pick<Goal, "id" | "name" | "status">[];
  git: GitLink[];
  followers: Named[];
  /** Whether the person's inbox has something new about it. */
  is_unread: boolean;
}

export type ItemChanges = Partial<Omit<FullItem, "field_values" | "id" | "key" | "comments" | "attachments" | "activity" | "waits_for" | "blocks" | "links" | "repeat" | "time" | "pages" | "goals" | "risks" | "git" | "followers" | "voters" | "votes" | "is_unread">> & {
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

/** What a completed sprint planned and finished. */
export interface SprintTotals extends Named {
  team_id: number;
  start_date: string;
  end_date: string;
  planned_items: number;
  planned_points: number;
  done_items: number;
  done_points: number;
}

/** A piece of work that was in a sprint, and what became of it. */
export type SprintWork = {
  is_planned: boolean;
  /** Its points when the sprint started, and when it was last in the sprint. */
  planned_points: number | null;
  points: number | null;
  outcome: "done" | "unfinished" | "cancelled" | "removed";
} & (
  | { id: number; key: string; title: string; type: ItemType; work_type_id: number | null }
  // Since deleted, or moved to another project.
  | { id: null }
);

/** How much work was in each column at the end of each day. */
export interface Flow {
  /** Counted as in days.ts. */
  first_day: number;
  /** One number for each day, by the column's id. Columns that held nothing are left out. */
  columns: Record<string, number[]>;
}

/** When a finished work item was asked for, started and finished. */
export interface WorkTimes {
  id: number;
  asked_at: string;
  /** Empty if it never went through a column for work in progress. */
  started_at: string | null;
  finished_at: string;
}

/** When someone is away. It shows in every project they are in. */
export interface DaysOff {
  id: number;
  user_id: number;
  start_date: string;
  end_date: string;
  /** Whether they still work for half of each day. */
  is_half: boolean;
}

export interface Capacity {
  /** The percentage of each person's working week that their team has. */
  time_shares: { team_id: number; user_id: number; time_share: number }[];
  days_off: DaysOff[];
}

export type Health = "on_track" | "at_risk" | "off_track";

export interface StatusReportSummary {
  id: number;
  day: string;
  health: Health;
  summary: string;
  created_by_name: string;
}

/** Work that a status report mentions. The list may be shorter than the count. */
export interface ReportedWork {
  count: number;
  items: { key: string; title: string; due_date: string | null; assignee: string | null }[];
}

export interface StatusReport extends StatusReportSummary {
  /** How many days it looks back, and forward. */
  period: number;
  risks: string;
  created_by: number;
  /** How things were when it was written. */
  figures: {
    progress: { total: number; done: number; in_progress: number; added: number };
    finished: ReportedWork;
    overdue: ReportedWork;
    held_up: ReportedWork;
    coming: ReportedWork;
    moved: { count: number; items: { key: string; title: string; before: string; now: string }[] };
    milestones: { name: string; date: string; is_reached: boolean; total: number; done: number }[];
    plan: { end: string | null; baseline: { name: string; end: string | null; slip: number | null } | null };
  };
}

/** Each person's hours for the coming weeks. Every list of hours has one number for each week. */
export interface Workload {
  /** The Monday that each week starts on. */
  weeks: string[];
  people: {
    user_id: number;
    available: number[];
    /** What their work in other projects needs. */
    elsewhere: number[];
    /** Their work in this project. `weeks` is null if it has no hours or no dates. */
    items: { id: number; weeks: number[] | null }[];
  }[];
}

export type RetroList = "good" | "bad" | "action";

/** Something a person said about a sprint. */
export interface RetroCard {
  id: number;
  list: RetroList;
  text: string;
  user_id: number;
  user_name: string;
  /** Whether it has become a work item. The rest is empty if that has since moved to another project. */
  is_made: boolean;
  item_key: string | null;
  state_name: string | null;
  category: Category | null;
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
  saveFile(await (await request("POST", path, body)).blob(), name);
}

/** Puts a file in the person's downloads. */
export function saveFile(file: Blob, name: string) {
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
