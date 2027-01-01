// Git servers for the installation, repositories for a project, and the links shown on a work item.

import { useCallback, useEffect, useState } from "react";
import { type GitLink, type FullItem, api, messageOf } from "./api";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, Problem, formatTime, textFrom } from "./ui";

type Kind = "github" | "forgejo";

interface GitServer {
  id: number;
  name: string;
  kind: Kind;
  address: string;
  certificate: string;
}

interface Repository {
  id: number;
  name: string;
  server_name: string;
  address: string;
  is_token_set: boolean;
  merged_state_id: number | null;
  /** Empty until the first check has finished. */
  checked_at: string | null;
  problem: string | null;
  /** Why build results can't be shown, if something stops us reading them. */
  build_problem: string | null;
}

const KIND_NAMES: Record<Kind, string> = { github: "GitHub", forgejo: "Forgejo" };

/** On the Admin page: which Git servers projects can use. */
export function GitServers() {
  const [servers, setServers] = useState<GitServer[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<GitServer | "new" | null>(null);
  const refresh = useCallback(async () => setServers(await api("GET", "/git-servers")), []);
  useEffect(() => void refresh().catch((cause) => setProblem(messageOf(cause))), [refresh]);

  return (
    <section>
      <h2>Git servers</h2>
      <p className="muted">
        Where your code lives. Project admins link repositories from these servers in their project's settings. On a network with no internet
        connection, add your own Forgejo server. Project Hub only contacts a server once a project uses it.
      </p>
      <Problem message={problem} />
      <ul className="settings-list">
        {servers.map((server) => (
          <li key={server.id}>
            <span className="grow">
              {server.name} <span className="muted">{server.address}</span>
            </span>
            <span className="tag">{KIND_NAMES[server.kind]}</span>
            <button aria-label={`Edit ${server.name}`} onClick={() => setEditing(server)}>
              Edit
            </button>
            <ConfirmButton
              label="Delete"
              question={`Delete the Git server ${server.name}? No project can be using it.`}
              onConfirm={async () => {
                setProblem(null);
                await api("DELETE", `/git-servers/${server.id}`).catch((cause) => setProblem(messageOf(cause)));
                await refresh();
              }}
            />
          </li>
        ))}
      </ul>
      <button className="primary" onClick={() => setEditing("new")}>
        Add Git server
      </button>
      {editing && <ServerForm server={editing === "new" ? null : editing} onClose={() => setEditing(null)} onSaved={refresh} />}
    </section>
  );
}

function ServerForm({ server, onClose, onSaved }: { server: GitServer | null; onClose: () => void; onSaved: () => Promise<void> }) {
  async function save(data: FormData) {
    const fields = Object.fromEntries(["name", "kind", "address", "certificate"].map((name) => [name, textFrom(data, name)]));
    await (server ? api("PATCH", `/git-servers/${server.id}`, fields) : api("POST", "/git-servers", fields));
    await onSaved();
    onClose();
  }
  return (
    <Dialog title={server ? `Edit ${server.name}` : "Add Git server"} onClose={onClose}>
      <Form submit={server ? "Save" : "Add Git server"} onSubmit={save} onCancel={onClose}>
        <div className="pair">
          <Field label="Name">
            <input name="name" required maxLength={100} autoFocus defaultValue={server?.name} />
          </Field>
          <Field label="Kind">
            <select name="kind" defaultValue={server?.kind ?? "forgejo"}>
              <option value="forgejo">Forgejo</option>
              <option value="github">GitHub</option>
            </select>
          </Field>
        </div>
        <Field label="Address" hint="The address people open in their browser.">
          <input name="address" type="url" required maxLength={300} defaultValue={server?.address} placeholder="https://git.example.com" />
        </Field>
        <Field
          label="Certificate authority (optional)"
          hint="Only needed if your organisation issues its own certificates. Paste the text that starts -----BEGIN CERTIFICATE-----."
        >
          <textarea name="certificate" rows={4} className="code" defaultValue={server?.certificate} />
        </Field>
      </Form>
    </Dialog>
  );
}

/** In project settings: the repositories whose news appears on work items. */
export function Repositories() {
  const { project, isAdmin } = useProject();
  const [repositories, setRepositories] = useState<Repository[]>([]);
  const [servers, setServers] = useState<GitServer[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [checking, setChecking] = useState<number | null>(null);
  const [editing, setEditing] = useState<Repository | "new" | null>(null);

  const refresh = useCallback(async () => setRepositories(await api("GET", `/projects/${project.id}/repositories`)), [project.id]);
  useEffect(() => {
    refresh().catch((cause) => setProblem(messageOf(cause)));
    api<GitServer[]>("GET", "/git-servers").then(setServers, () => {});
  }, [refresh]);

  // The first look at a repository can take a while, so keep an eye on it.
  const isWaiting = repositories.some((repository) => repository.checked_at === null);
  useEffect(() => {
    if (!isWaiting) return;
    const timer = setInterval(() => void refresh().catch(() => {}), 2000);
    return () => clearInterval(timer);
  }, [isWaiting, refresh]);

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    await action().catch((cause) => setProblem(messageOf(cause)));
    await refresh().catch(() => {});
  }

  const stateName = (id: number | null) => project.states.find((state) => state.id === id)?.name;
  return (
    <section>
      <h2>Git repositories</h2>
      <p className="muted">
        Mention a work item, such as {project.key}-12, in a commit, branch name or pull request, and it appears on that work item. Project Hub
        looks for news every five minutes.
      </p>
      <Problem message={problem} />
      <ul className="settings-list">
        {repositories.map((repository) => (
          <li key={repository.id}>
            <span className="grow">
              <a href={repository.address} target="_blank" rel="noreferrer">
                {repository.name}
              </a>{" "}
              <span className="muted">
                on {repository.server_name}.{" "}
                {repository.checked_at ? `Checked ${formatTime(repository.checked_at)}.` : "Reading it for the first time…"}
                {repository.merged_state_id && ` Merged work moves to ${stateName(repository.merged_state_id)}.`}
              </span>
              <Problem message={repository.problem} />
              {repository.build_problem && <p className="muted">Build results can't be shown. {repository.build_problem}</p>}
            </span>
            <button
              disabled={checking !== null}
              onClick={async () => {
                setChecking(repository.id);
                await attempt(() => api("POST", `/repositories/${repository.id}/check`));
                setChecking(null);
              }}
            >
              {checking === repository.id ? "Checking…" : "Check now"}
            </button>
            <button aria-label={`Edit ${repository.name}`} onClick={() => setEditing(repository)}>
              Edit
            </button>
            <ConfirmButton
              label="Unlink"
              question={`Unlink ${repository.name}? Its commits, branches and pull requests disappear from work items. Nothing on the Git server changes.`}
              onConfirm={() => attempt(() => api("DELETE", `/repositories/${repository.id}`))}
            />
          </li>
        ))}
      </ul>
      {servers.length > 0 ? (
        <button className="primary" onClick={() => setEditing("new")}>
          Link a repository
        </button>
      ) : (
        <p className="muted">An administrator needs to add a Git server on the Admin page first.</p>
      )}
      {editing && isAdmin && (
        <RepositoryForm repository={editing === "new" ? null : editing} servers={servers} onClose={() => setEditing(null)} onSaved={refresh} />
      )}
    </section>
  );
}

function RepositoryForm(props: { repository: Repository | null; servers: GitServer[]; onClose: () => void; onSaved: () => Promise<void> }) {
  const { repository, servers, onClose } = props;
  const { project } = useProject();
  const [serverId, setServerId] = useState(servers[0]?.id);
  const kind = servers.find((server) => (repository ? server.name === repository.server_name : server.id === serverId))?.kind;

  async function save(data: FormData) {
    const token = textFrom(data, "token");
    const merged_state_id = Number(data.get("merged_state_id")) || null;
    if (repository) {
      // An empty box keeps the token we have, so removing it needs its own tick box.
      const change = data.has("remove_token") ? { token: "" } : token ? { token } : {};
      await api("PATCH", `/repositories/${repository.id}`, { ...change, merged_state_id });
      await api("POST", `/repositories/${repository.id}/check`);
    } else {
      await api("POST", `/projects/${project.id}/repositories`, { server_id: serverId, name: textFrom(data, "name"), token, merged_state_id });
    }
    await props.onSaved();
    onClose();
  }

  const permissions =
    kind === "github"
      ? "On GitHub, make a fine-grained token with read-only access to this repository's Pull requests, Actions and Commit statuses. Give it read-only access to Contents, or read and write to create branches from work items."
      : "In Forgejo, open Settings, then Applications, and make a token that can read repositories, or read and write them to create branches from work items.";
  return (
    <Dialog title={repository ? `Edit ${repository.name}` : "Link a repository"} onClose={onClose}>
      <Form submit={repository ? "Save" : "Link repository"} onSubmit={save} onCancel={onClose}>
        {!repository && (
          <>
            <Field label="Git server">
              <select value={serverId} onChange={(event) => setServerId(Number(event.target.value))}>
                {servers.map((server) => (
                  <option key={server.id} value={server.id}>
                    {server.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Repository" hint="The owner and name, or paste its web address.">
              <input name="name" required autoFocus placeholder="our-team/website" />
            </Field>
          </>
        )}
        <Field
          label={repository?.is_token_set ? "New access token (leave empty to keep the present one)" : "Access token (needed for private repositories)"}
          hint={`${permissions} Project Hub only writes when someone creates a branch.`}
        >
          <input name="token" type="password" autoComplete="off" />
        </Field>
        {repository?.is_token_set && (
          <label className="check">
            <input name="remove_token" type="checkbox" /> Remove the present token
          </label>
        )}
        <Field label="When a pull request is merged" hint="Applies to work items named in its title or branch.">
          <select name="merged_state_id" defaultValue={repository?.merged_state_id ?? ""}>
            <option value="">Leave its work items where they are</option>
            {project.states.map((state) => (
              <option key={state.id} value={state.id}>
                Move its work items to {state.name}
              </option>
            ))}
          </select>
        </Field>
      </Form>
    </Dialog>
  );
}

const HEADINGS: Record<GitLink["kind"], string> = { pull: "Pull requests", branch: "Branches", commit: "Commits" };
const BUILD_NAMES = { passed: "Checks passed", failed: "Checks failed", running: "Checks running" };
const STATUS_NAMES = { open: "Open", draft: "Draft", merged: "Merged", closed: "Closed" };

/** On a work item: everything in Git that mentions it. */
export function GitLinks({ links }: { links: GitLink[] }) {
  return (Object.keys(HEADINGS) as GitLink["kind"][]).map((kind) => {
    const found = links.filter((link) => link.kind === kind);
    if (found.length === 0) return null;
    return (
      <div key={kind}>
        <h3>{HEADINGS[kind]}</h3>
        <ul className="files git-links">
          {found.map((link) => (
            <li key={`${link.repository} ${link.ref}`}>
              {link.status && <span className={`tag ${link.status}`}>{STATUS_NAMES[link.status]}</span>}
              <span>
                <a href={link.url} target="_blank" rel="noreferrer">
                  {kind === "pull" && `#${link.ref} `}
                  {link.title || link.ref}
                </a>{" "}
                <span className="muted">
                  {[kind === "commit" && link.ref.slice(0, 7), link.author, link.happened_at && formatTime(link.happened_at), link.repository]
                    .filter(Boolean)
                    .join(", ")}
                </span>
                {link.build && (
                  <span className={`build ${link.build}`}>
                    {BUILD_NAMES[link.build]}
                    {link.build_detail && <span className="muted">: {link.build_detail}</span>}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      </div>
    );
  });
}

/** Such as WEB-12-fit-the-rack. */
function branchName(item: FullItem) {
  const words = item.title
    .normalize("NFD")
    .toLowerCase()
    .replace(/[^a-z0-9\s-]/g, "")
    .split(/[\s-]+/)
    .filter(Boolean);
  const name = [item.key, ...words].join("-");
  // Cut long titles at the end of a word.
  return name.length <= 60 ? name : name.slice(0, 61).replace(/-[^-]*$/, "");
}

/** On a work item: creates a branch for it, where a repository has a token that might allow it. */
export function CreateBranch({ item, onCreated }: { item: FullItem; onCreated: () => Promise<unknown> }) {
  const { project } = useProject();
  const [repositories, setRepositories] = useState<Repository[]>([]);
  const [isOpen, setOpen] = useState(false);
  useEffect(() => {
    // Without the list there is just no button.
    api<Repository[]>("GET", `/projects/${project.id}/repositories`).then((all) => setRepositories(all.filter((one) => one.is_token_set)), () => {});
  }, [project.id]);

  if (repositories.length === 0) return null;
  return (
    <p>
      <button onClick={() => setOpen(true)}>Create a branch</button>
      {isOpen && (
        <Dialog title={`Create a branch for ${item.key}`} onClose={() => setOpen(false)}>
          <Form
            submit="Create branch"
            onCancel={() => setOpen(false)}
            onSubmit={async (data) => {
              await api("POST", `/items/${item.id}/branch`, { repository_id: Number(data.get("repository_id")), name: textFrom(data, "name") });
              await onCreated();
              setOpen(false);
            }}
          >
            {repositories.length === 1 ? (
              <input type="hidden" name="repository_id" value={repositories[0]!.id} />
            ) : (
              <Field label="Repository">
                <select name="repository_id">
                  {repositories.map((repository) => (
                    <option key={repository.id} value={repository.id}>
                      {repository.name}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            <Field label="Branch name" hint="It starts from the newest commit on the repository's main branch.">
              <input name="name" required maxLength={200} autoFocus defaultValue={branchName(item)} />
            </Field>
          </Form>
        </Dialog>
      )}
    </p>
  );
}
