// Loads a project once and shares it with the board, backlog, table, sprint and settings screens.

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { Backlog } from "./backlog";
import { Bin } from "./bin";
import { Board } from "./board";
import { Calendar } from "./calendar";
import { DashboardPage } from "./dashboard";
import { Estimates } from "./estimates";
import { type Account, type Item, type ItemChanges, type Project, type ProjectSummary, type SavedView, type State, api, messageOf } from "./api";
import { typeOf } from "./choices";
import { type Filters, NO_FILTERS, withoutDeletedFields } from "./filter-rules";
import { ItemPanel } from "./item-panel";
import { Link, navigate, useLocation, withItem } from "./router";
import { Planning } from "./planning";
import { Settings } from "./settings";
import { Sprints } from "./sprints";
import { TableView } from "./table";
import { Timeline } from "./timeline";
import { Overview } from "./overview";
import { ArchivedNotice } from "./put-away";
import { Requests } from "./requests";
import { TypeIcon } from "./type-icons";
import { Problem } from "./ui";
import { Wiki } from "./wiki";

/** How often to look for other people's changes. */
const REFRESH_EVERY = 15_000;

const TABS = [
  ["overview", "Overview"],
  ["dashboard", "Dashboard"],
  ["board", "Board"],
  ["backlog", "Backlog"],
  ["table", "Table"],
  ["sprints", "Sprints"],
  ["planning", "Planning"],
  ["calendar", "Calendar"],
  ["timeline", "Timeline"],
  ["estimates", "Estimates"],
  ["wiki", "Wiki"],
  ["requests", "Requests"],
  ["settings", "Settings"],
] as const;

interface ProjectContext {
  project: Project;
  items: Item[];
  /** Every project the person can open. */
  projects: ProjectSummary[];
  account: Account;
  /** False for viewers, and in an archived project, where people can look but not change anything. */
  canEdit: boolean;
  isAdmin: boolean;
  stateOf: (item: Item) => State | undefined;
  refresh: () => Promise<void>;
  /** Does something, then reloads. Problems appear at the top of the page. */
  attempt: (action: () => Promise<unknown>) => Promise<void>;
  /** Puts a card in front of another one (or last, for null), changing other fields with it. */
  move: (item: Item, beforeId: number | null, changes: ItemChanges) => Promise<void>;
  /** Changes some of a work item's fields. */
  save: (item: Item, changes: ItemChanges) => Promise<void>;
  /** What the board, backlog, table and calendar are narrowed to. */
  filters: Filters;
  setFilters: (filters: Filters) => void;
  /** The saved view the filters came from, if any. */
  viewId: number | null;
  chooseView: (view: Pick<SavedView, "id" | "filters">) => void;
}

interface Shown {
  filters: Filters;
  viewId: number | null;
}

/** Keeps the filters while someone looks at other screens or reloads the page, until they close the tab. */
function useShown(storageName: string) {
  const [shown, setShown] = useState<Shown>(() => {
    const saved = sessionStorage.getItem(storageName);
    return saved ? (JSON.parse(saved) as Shown) : { filters: NO_FILTERS, viewId: null };
  });
  useEffect(() => sessionStorage.setItem(storageName, JSON.stringify(shown)), [storageName, shown]);
  return [shown, setShown] as const;
}

const Context = createContext<ProjectContext | null>(null);

export function useProject(): ProjectContext {
  const value = useContext(Context);
  if (!value) throw new Error("useProject only works inside a project page");
  return value;
}

/** The icon for the type of a work item in this project. */
export function ItemIcon({ item }: { item: Pick<Item, "type" | "work_type_id"> }) {
  return <TypeIcon {...typeOf(item, useProject().project)} />;
}

/** What a work item will look like after a change, before the server has answered. */
function changed(item: Item, { field_values, ...changes }: ItemChanges): Item {
  const values = Object.entries({ ...item.field_values, ...field_values }).filter(([, value]) => value !== null && value !== false && value !== "");
  const state_since = (changes.state_id ?? item.state_id) === item.state_id ? item.state_since : new Date().toISOString();
  return { ...item, state_since, ...changes, field_values: Object.fromEntries(values) as Item["field_values"] };
}

export function ProjectPage(props: {
  projectKey: string;
  tab: string;
  /** The page or estimate that is open, when the address names one. */
  selected: string;
  /** What comes after that in the address, such as "print" for an estimate, or a sprint for its retrospective. */
  detail: string;
  account: Account;
  projects: ProjectSummary[];
  onProjectChanged: () => Promise<void>;
}) {
  const { projectKey, tab, selected, detail, account, projects } = props;
  const { itemKey } = useLocation();
  const [project, setProject] = useState<Project | null>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [shown, setShown] = useShown(`filters ${account.id} ${projectKey}`);

  const refresh = useCallback(async () => {
    const latest = await api<Project>("GET", `/projects/${encodeURIComponent(projectKey)}`);
    const latestItems = await api<Item[]>("GET", `/projects/${latest.id}/items`);
    setProject(latest);
    setItems(latestItems);
  }, [projectKey]);

  useEffect(() => {
    refresh().catch((cause) => setProblem(messageOf(cause)));
    const timer = setInterval(() => {
      if (!document.hidden) refresh().catch(() => {});
    }, REFRESH_EVERY);
    return () => clearInterval(timer);
  }, [refresh]);

  const value = useMemo<ProjectContext | null>(() => {
    if (!project) return null;
    const filters = withoutDeletedFields(shown.filters, project);
    const states = new Map(project.states.map((state) => [state.id, state]));
    async function attempt(action: () => Promise<unknown>) {
      setProblem(null);
      try {
        await action();
      } catch (cause) {
        setProblem(messageOf(cause));
      }
      await refresh().catch(() => {});
    }
    return {
      project,
      items,
      projects,
      account,
      canEdit: project.role !== "viewer" && !project.is_archived,
      isAdmin: project.role === "admin" && !project.is_archived,
      stateOf: (item) => states.get(item.state_id),
      refresh,
      attempt,
      move(item, beforeId, changes) {
        // Show the card in its new place straight away. The reload afterwards corrects it if the server refused.
        setItems((current) => {
          const others = current.filter((other) => other.id !== item.id);
          const index = beforeId === null ? others.length : others.findIndex((other) => other.id === beforeId);
          return others.toSpliced(index < 0 ? others.length : index, 0, changed(item, changes));
        });
        return attempt(() => api("POST", `/items/${item.id}/move`, { before_id: beforeId, changes }));
      },
      save(item, changes) {
        // Shown straight away, and corrected by the reload, as in `move`.
        setItems((current) => current.map((other) => (other.id === item.id ? changed(other, changes) : other)));
        return attempt(() => api("PATCH", `/items/${item.id}`, changes));
      },
      filters,
      // Clearing everything leaves the view too. Other changes can be saved back to it.
      setFilters: (filters) => setShown((current) => ({ filters, viewId: filters === NO_FILTERS ? null : current.viewId })),
      viewId: shown.viewId,
      chooseView: (view) => setShown({ filters: view.filters, viewId: view.id }),
    };
  }, [project, items, projects, account, refresh, shown, setShown]);

  if (!value) return <Problem message={problem} />;
  return (
    <Context value={value}>
      <header className="project-header">
        <h1>{value.project.name}</h1>
        <nav className="tabs" aria-label="Project">
          {TABS.filter(([name]) => {
            // Estimates show rates, so viewers can't open them.
            if (name === "estimates") return value.project.role !== "viewer";
            if (name === "requests") return value.project.has_requests || tab === "requests";
            return name !== "planning" || value.project.is_safe_on;
          }).map(([name, title]) => (
            <Link key={name} href={`/p/${projectKey}/${name}`} aria-current={tab === name ? "page" : undefined}>
              {title}
              {name === "requests" && value.project.requests_waiting > 0 && <span className="count">{value.project.requests_waiting}</span>}
            </Link>
          ))}
        </nav>
      </header>
      <Problem message={problem} />
      {value.project.is_archived && <ArchivedNotice onChanged={props.onProjectChanged} />}
      {tab === "overview" && <Overview />}
      {tab === "dashboard" && <DashboardPage screen={selected} reportId={Number(detail) || null} />}
      {tab === "board" && <Board />}
      {tab === "backlog" && <Backlog />}
      {tab === "table" && <TableView />}
      {tab === "sprints" && <Sprints screen={selected} sprintId={Number(detail) || null} />}
      {tab === "planning" && <Planning screen={selected} />}
      {tab === "calendar" && <Calendar selected={selected} />}
      {tab === "timeline" && <Timeline screen={selected} />}
      {tab === "estimates" && value.project.role !== "viewer" && <Estimates selected={selected} screen={detail} />}
      {tab === "wiki" && <Wiki selected={selected} />}
      {tab === "requests" && value.project.role !== "viewer" && <Requests screen={selected} />}
      {tab === "settings" && (selected === "bin" && value.canEdit ? <Bin /> : <Settings onChanged={props.onProjectChanged} />)}
      {itemKey && <ItemPanel key={itemKey} itemKey={itemKey} onClose={() => navigate(withItem(null))} />}
    </Context>
  );
}
