// The frame around every screen: who is signed in, the sidebar, and which page to show.

import { useCallback, useEffect, useState } from "react";
import { ApiGuide } from "./access";
import { Account as AccountPage } from "./account";
import { Admin } from "./admin";
import { type Account, type ProjectSummary, api, messageOf } from "./api";
import { AskForm, Asked } from "./ask";
import { AuditLog } from "./audit";
import { Home } from "./home";
import { Inbox, useUnreadCount } from "./inbox";
import { NewProject } from "./new-project";
import { ProjectPage } from "./project";
import { PutAwayProjects } from "./put-away";
import { Link, useLocation } from "./router";
import { SearchButton } from "./search";
import { SignIn } from "./sign-in";
import { TimeReport } from "./time-report";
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
  const [, page = "", projectKey = "", tab = "board", selected = "", detail = ""] = path.split("/");

  const loadProjects = useCallback(async () => setProjects(await api("GET", "/projects")), []);
  useEffect(() => void loadProjects().catch(() => {}), [loadProjects]);

  async function signOut() {
    await api("POST", "/logout").catch(() => {});
    window.dispatchEvent(new Event("signed-out"));
  }

  const here = (address: string) => (path === address ? "page" : undefined);
  return (
    <div className="frame">
      <nav className="sidebar" aria-label="Main">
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
          Time
        </Link>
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
        {page === "time" && <Time screen={projectKey} projects={projects} />}
        {page === "admin" && account.is_admin && (projectKey === "audit" ? <AuditLog /> : <Admin account={account} />)}
        {page === "account" && (projectKey === "api" ? <ApiGuide /> : <AccountPage account={account} onChanged={onChanged} />)}
      </main>
      {creating && <NewProject onClose={() => setCreating(false)} onCreated={loadProjects} />}
    </div>
  );
}

function Time({ screen, projects }: { screen: string; projects: ProjectSummary[] }) {
  const isReport = screen === "reports";
  return (
    <div className="page">
      <div className="toolbar">
        <h1>Time</h1>
        <nav className="tabs" aria-label="Time">
          <Link href="/time" aria-current={isReport ? undefined : "page"}>
            Your week
          </Link>
          <Link href="/time/reports" aria-current={isReport ? "page" : undefined}>
            Reports
          </Link>
        </nav>
      </div>
      {isReport ? <TimeReport projects={projects} /> : <Timesheet projects={projects} />}
    </div>
  );
}
