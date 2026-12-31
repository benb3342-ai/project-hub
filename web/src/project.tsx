// Loads a project once and shares it with the board, backlog, sprint and settings screens.

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { Backlog } from "./backlog";
import { Board } from "./board";
import { Estimates } from "./estimates";
import { type Account, type Item, type ItemChanges, type Project, type State, api, messageOf } from "./api";
import { ItemPanel } from "./item-panel";
import { Link, navigate, useLocation, withItem } from "./router";
import { Planning } from "./planning";
import { Settings } from "./settings";
import { Sprints } from "./sprints";
import { Timeline } from "./timeline";
import { Problem } from "./ui";
import { Wiki } from "./wiki";

/** How often to look for other people's changes. */
const REFRESH_EVERY = 15_000;

const TABS = [
  ["board", "Board"],
  ["backlog", "Backlog"],
  ["sprints", "Sprints"],
  ["planning", "Planning"],
  ["timeline", "Timeline"],
  ["estimates", "Estimates"],
  ["wiki", "Wiki"],
  ["settings", "Settings"],
] as const;

interface ProjectContext {
  project: Project;
  items: Item[];
  account: Account;
  /** False for viewers, who can look but not change anything. */
  canEdit: boolean;
  isAdmin: boolean;
  stateOf: (item: Item) => State | undefined;
  refresh: () => Promise<void>;
  /** Does something, then reloads. Problems appear at the top of the page. */
  attempt: (action: () => Promise<unknown>) => Promise<void>;
  /** Puts a card in front of another one (or last, for null), changing other fields with it. */
  move: (item: Item, beforeId: number | null, changes: ItemChanges) => Promise<void>;
}

const Context = createContext<ProjectContext | null>(null);

export function useProject(): ProjectContext {
  const value = useContext(Context);
  if (!value) throw new Error("useProject only works inside a project page");
  return value;
}

export function ProjectPage(props: {
  projectKey: string;
  tab: string;
  /** The page or estimate that is open, when the address names one. */
  selected: string;
  account: Account;
  onProjectChanged: () => Promise<void>;
}) {
  const { projectKey, tab, selected, account } = props;
  const { itemKey } = useLocation();
  const [project, setProject] = useState<Project | null>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [problem, setProblem] = useState<string | null>(null);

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
      account,
      canEdit: project.role !== "viewer",
      isAdmin: project.role === "admin",
      stateOf: (item) => states.get(item.state_id),
      refresh,
      attempt,
      move(item, beforeId, changes) {
        // Show the card in its new place straight away. The reload afterwards corrects it if the server refused.
        setItems((current) => {
          const others = current.filter((other) => other.id !== item.id);
          const index = beforeId === null ? others.length : others.findIndex((other) => other.id === beforeId);
          return others.toSpliced(index < 0 ? others.length : index, 0, { ...item, ...changes });
        });
        return attempt(() => api("POST", `/items/${item.id}/move`, { before_id: beforeId, changes }));
      },
    };
  }, [project, items, account, refresh]);

  if (!value) return <Problem message={problem} />;
  return (
    <Context value={value}>
      <header className="project-header">
        <h1>{value.project.name}</h1>
        <nav className="tabs" aria-label="Project">
          {TABS.filter(([name]) => {
            // Estimates show rates, so viewers can't open them.
            if (name === "estimates") return value.canEdit;
            return name !== "planning" || value.project.is_safe_on;
          }).map(([name, title]) => (
            <Link key={name} href={`/p/${projectKey}/${name}`} aria-current={tab === name ? "page" : undefined}>
              {title}
            </Link>
          ))}
        </nav>
      </header>
      <Problem message={problem} />
      {tab === "board" && <Board />}
      {tab === "backlog" && <Backlog />}
      {tab === "sprints" && <Sprints />}
      {tab === "planning" && <Planning screen={selected} />}
      {tab === "timeline" && <Timeline />}
      {tab === "estimates" && value.canEdit && <Estimates selected={selected} />}
      {tab === "wiki" && <Wiki selected={selected} />}
      {tab === "settings" && <Settings onChanged={props.onProjectChanged} />}
      {itemKey && <ItemPanel key={itemKey} itemKey={itemKey} onClose={() => navigate(withItem(null))} />}
    </Context>
  );
}
