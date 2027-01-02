// The frame around every screen: who is signed in, the sidebar, and which page to show.

import { useCallback, useEffect, useState } from "react";
import { ApiGuide } from "./access";
import { Account as AccountPage } from "./account";
import { Admin } from "./admin";
import { type Account, type ProjectSummary, api, messageOf } from "./api";
import { AskForm, Asked } from "./ask";
import { AllProjects } from "./all-projects";
import { AuditLog } from "./audit";
import { CommandKeys, open, useCommands } from "./commands";
import { Goals } from "./goals";
import { Home } from "./home";
import { Inbox, useUnreadCount } from "./inbox";
import { NewProject } from "./new-project";
import { ProjectPage } from "./project";
import { PutAwayProjects } from "./put-away";
import { Link, navigate, useLocation } from "./router";
import { RoadmapPage } from "./roadmap";
import { SearchButton } from "./search";
import { SignIn } from "./sign-in";
import { TimeApprovals, useWaitingWeeks } from "./time-approval";
import { TimeReport } from "./time-report";
import { RunningTimer } from "./timer";
import { Timesheet } from "./timesheet";
import { Avatar, Problem } from "./ui";

export function App() {
  const { path } = useLocation();
  const [, page, token] = path.split("/");
  // These two work without signing in.
  if (page === "ask" && token) return <AskForm key={token} token={token} />;
  if (page === "asked" && token) return <Asked key={token} token={token} />;
  return <Everything />;
}

function Everything() {
  // undefined while we find out, null when nobody is signed in
  const [account, setAccount] = useState<Account | null | undefined>();
  const [problem, setProblem] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setAccount(await api<Account>("GET", "/me"));
    } catch (cause) {
      if ((cause as { status?: number }).status === 401) setAccount(null);
      else setProblem(messageOf(cause));
    }
  }, []);

  useEffect(() => {
    void refresh();
    const signedOut = () => setAccount(null);
    window.addEventListener("signed-out", signedOut);
    return () => window.removeEventListener("signed-out", signedOut);
  }, [refresh]);

  if (problem) return <Problem message={problem} />;
  if (account === undefined) return null;
  if (account === null) return <SignIn onSignedIn={refresh} />;
  return <SignedIn account={account} onChanged={refresh} />;
}

function SignedIn({ account, onChanged }: { account: Account; onChanged: () => Promise<void> }) {
  const { path } = useLocation();
  const [projects, setProjects] = useState<ProjectSummary[]>([]);
  const [creating, setCreating] = useState(false);
  const current = projects.filter((project) => !project.is_archived);
  const unread = useUnreadCount();
  const waitingWeeks = useWaitingWeeks();
  const [, page = "", projectKey = "", tab = "board", selected = "", detail = ""] = path.split("/");

  const loadProjects = useCallback(async () => setProjects(await api("GET", "/projects")), []);
  useEffect(() => void loadProjects().catch(() => {}), [loadProjects]);

  async function signOut() {
    await api("POST", "/logout").catch(() => {});
    window.dispatchEvent(new Event("signed-out"));
  }

  const go = (to: string) => () => navigate(to);
  useCommands([
    { name: "Go to Home", group: "Everywhere", keys: "g h", run: go("/") },
    { name: "Go to Inbox", group: "Everywhere", keys: "g i", run: go("/inbox") },
    { name: "Go to Time", group: "Everywhere", keys: "g t", run: go("/time") },
    { name: "Go to Goals", group: "Everywhere", run: go("/goals") },
    { name: "Go to Roadmap", group: "Everywhere", run: go("/roadmap") },
    { name: "Go to All timelines", group: "Everywhere", run: go("/timeline") },
    ...current.map((project) => ({ name: `Open ${project.name}`, group: "Projects", isQuiet: project.key === projectKey, run: go(`/p/${project.key}/board`) })),
    { name: "Create a project", group: "Everywhere", run: () => setCreating(true) },
    ...(account.is_admin ? [{ name: "Go to Admin", group: "Everywhere", run: go("/admin") }] : []),
    { name: "Go to your account", group: "Everywhere", run: go("/account") },
    { name: "Go to archived projects", group: "Everywhere", isQuiet: true, run: go("/projects") },
    { name: "Search", group: "Everywhere", keys: "/", isQuiet: true, run: () => open("menu") },
    { name: "Show the keyboard shortcuts", group: "Everywhere", keys: "?", run: () => open("keys") },
    { name: "Sign out", group: "Everywhere", isQuiet: true, run: () => void signOut() },
  ]);

  // On a phone the sidebar is hidden until someone opens it.
  const [isMenuOpen, setMenuOpen] = useState(false);
  useEffect(() => setMenuOpen(false), [path]);

  const here = (address: string) => (path === address ? "page" : undefined);
  return (
    <div className="frame">
      <header className="phone-bar">
        <button className="quiet" aria-label="Menu" aria-expanded={isMenuOpen} onClick={() => setMenuOpen(!isMenuOpen)}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M3 5h14M3 10h14M3 15h14" />
          </svg>
        </button>
        <Link href="/" className="brand">
          <img src="/icon.svg" alt="" /> Project Hub
        </Link>
        <button className="quiet" aria-label="Search" onClick={() => open("menu")}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <circle cx="9" cy="9" r="5.5" />
            <path d="m13 13 4 4" />
          </svg>
        </button>
        <Link href="/inbox" className="phone-inbox" aria-label={unread > 0 ? `Inbox, ${unread} unread` : "Inbox"}>
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M3 11.5 5.5 4h9l2.5 7.5V16H3zM3 11.5h4.5a2.5 2.5 0 0 0 5 0H17" />
          </svg>
          {unread > 0 && <span className="count">{unread}</span>}
        </Link>
      </header>
      {isMenuOpen && <div className="phone-shade" onClick={() => setMenuOpen(false)} />}
      <nav className={isMenuOpen ? "sidebar open" : "sidebar"} aria-label="Main">
        <Link href="/" className="brand">
          <img src="/icon.svg" alt="" /> Project Hub
        </Link>
        <SearchButton />
        <Link href="/" aria-current={here("/")}>
          Home
        </Link>
        <Link href="/inbox" aria-current={here("/inbox")}>
          Inbox {unread > 0 && <span className="count" aria-label={`${unread} unread`}>{unread}</span>}
        </Link>
        <Link href="/time" aria-current={page === "time" ? "page" : undefined}>
          Time {waitingWeeks > 0 && <span className="count" aria-label={`${waitingWeeks} to approve`}>{waitingWeeks}</span>}
        </Link>
        <RunningTimer />
        <Link href="/goals" aria-current={page === "goals" ? "page" : undefined}>
          Goals
        </Link>
        <Link href="/roadmap" aria-current={here("/roadmap")}>
          Roadmap
        </Link>
        {current.length > 1 && (
          <Link href="/timeline" aria-current={here("/timeline")}>
            All timelines
          </Link>
        )}
        <h2>Projects</h2>
        {current.map((project) => (
          <Link
            key={project.id}
            href={`/p/${project.key}/board`}
            aria-current={page === "p" && projectKey === project.key ? "page" : undefined}
          >
            <span className="project-key">{project.key}</span> {project.name}
          </Link>
        ))}
        <button className="quiet" onClick={() => setCreating(true)}>
          + New project
        </button>
        <Link href="/projects" className="muted" aria-current={here("/projects")}>
          Archived projects
        </Link>
        <div className="sidebar-end">
          {account.is_admin && (
            <Link href="/admin" aria-current={page === "admin" ? "page" : undefined}>
              Admin
            </Link>
          )}
          <Link href="/account" aria-current={page === "account" ? "page" : undefined}>
            <Avatar name={account.name} /> {account.name}
          </Link>
          <button className="quiet" onClick={signOut}>
            Sign out
          </button>
        </div>
      </nav>
      <main>
        {page === "" && <Home hasProjects={current.length > 0} onCreate={() => setCreating(true)} />}
        {page === "p" && (
          <ProjectPage key={projectKey} projectKey={projectKey} tab={tab} selected={selected} detail={detail} account={account} projects={projects} onProjectChanged={loadProjects} />
        )}
        {page === "projects" && <PutAwayProjects onChanged={loadProjects} />}
        {page === "inbox" && <Inbox unread={unread} />}
        {page === "goals" && <Goals selected={Number(projectKey) || null} projects={projects} account={account} />}
        {page === "roadmap" && <RoadmapPage projects={projects} account={account} />}
        {page === "timeline" && <AllProjects />}
        {page === "time" && <Time screen={projectKey} projects={projects} waiting={waitingWeeks} />}
        {page === "admin" && account.is_admin && (projectKey === "audit" ? <AuditLog /> : <Admin account={account} />)}
        {page === "account" && (projectKey === "api" ? <ApiGuide /> : <AccountPage account={account} onChanged={onChanged} />)}
      </main>
      <CommandKeys />
      {creating && <NewProject onClose={() => setCreating(false)} onCreated={loadProjects} />}
    </div>
  );
}

const TIME_SCREENS = [
  ["", "Your week"],
  ["reports", "Reports"],
  ["approval", "Approval"],
] as const;

function Time({ screen, projects, waiting }: { screen: string; projects: ProjectSummary[]; waiting: number }) {
  const current = TIME_SCREENS.find(([name]) => name === screen)?.[0] ?? "";
  return (
    <div className="page">
      <div className="toolbar">
        <h1>Time</h1>
        <nav className="tabs" aria-label="Time">
          {TIME_SCREENS.map(([name, title]) => (
            <Link key={name} href={name ? `/time/${name}` : "/time"} aria-current={current === name ? "page" : undefined}>
              {title} {name === "approval" && waiting > 0 && <span className="count">{waiting}</span>}
            </Link>
          ))}
        </nav>
      </div>
      {current === "" && <Timesheet projects={projects} />}
      {current === "reports" && <TimeReport projects={projects} />}
      {current === "approval" && <TimeApprovals />}
    </div>
  );
}
