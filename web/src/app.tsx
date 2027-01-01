// The frame around every screen: who is signed in, the sidebar, and which page to show.

import { useCallback, useEffect, useState } from "react";
import { Account as AccountPage } from "./account";
import { Admin } from "./admin";
import { type Account, type ProjectSummary, api, messageOf } from "./api";
import { Home } from "./home";
import { Inbox, useUnreadCount } from "./inbox";
import { ProjectPage } from "./project";
import { Link, navigate, useLocation } from "./router";
import { SearchButton } from "./search";
import { SignIn } from "./sign-in";
import { TimeReport } from "./time-report";
import { Timesheet } from "./timesheet";
import { Avatar, Dialog, Field, Form, Problem, textFrom } from "./ui";

export function App() {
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
        {projects.map((project) => (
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
        <div className="sidebar-end">
          {account.is_admin && (
            <Link href="/admin" aria-current={here("/admin")}>
              Admin
            </Link>
          )}
          <Link href="/account" aria-current={here("/account")}>
            <Avatar name={account.name} /> {account.name}
          </Link>
          <button className="quiet" onClick={signOut}>
            Sign out
          </button>
        </div>
      </nav>
      <main>
        {page === "" && <Home hasProjects={projects.length > 0} onCreate={() => setCreating(true)} />}
        {page === "p" && (
          <ProjectPage key={projectKey} projectKey={projectKey} tab={tab} selected={selected} detail={detail} account={account} projects={projects} onProjectChanged={loadProjects} />
        )}
        {page === "inbox" && <Inbox unread={unread} />}
        {page === "time" && <Time screen={projectKey} projects={projects} />}
        {page === "admin" && account.is_admin && <Admin account={account} />}
        {page === "account" && <AccountPage account={account} onChanged={onChanged} />}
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

function NewProject({ onClose, onCreated }: { onClose: () => void; onCreated: () => Promise<void> }) {
  const [key, setKey] = useState("");
  const [keyEdited, setKeyEdited] = useState(false);

  /** Suggests initials for several words ("Office Move" gives OM), or the first letters of one. */
  function suggestKey(name: string) {
    if (keyEdited) return;
    const words = name.toUpperCase().replace(/[^A-Z0-9 ]/g, "").split(" ").filter(Boolean);
    setKey(words.length > 1 ? words.map((word) => word[0]).join("").slice(0, 10) : (words[0] ?? "").slice(0, 4));
  }

  async function create(data: FormData) {
    const project = await api<{ key: string }>("POST", "/projects", {
      name: textFrom(data, "name"),
      key,
      description: textFrom(data, "description"),
    });
    await onCreated();
    onClose();
    navigate(`/p/${project.key}/backlog`);
  }

  return (
    <Dialog title="New project" onClose={onClose}>
      <Form submit="Create project" onSubmit={create} onCancel={onClose}>
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus onChange={(event) => suggestKey(event.target.value)} />
        </Field>
        <Field label="Key" hint={`Starts every work item's number, such as ${key || "WEB"}-1. It can't be changed later.`}>
          <input
            required
            minLength={2}
            maxLength={10}
            value={key}
            onChange={(event) => {
              setKey(event.target.value.toUpperCase());
              setKeyEdited(true);
            }}
          />
        </Field>
        <Field label="Description (optional)">
          <textarea name="description" rows={3} />
        </Field>
      </Form>
    </Dialog>
  );
}
