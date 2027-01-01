// Putting projects away: archiving and deleting one in its settings, and the page that brings them back.

import { useCallback, useEffect, useState } from "react";
import { type Role, api, messageOf } from "./api";
import { useProject } from "./project";
import { Link, navigate } from "./router";
import { Dialog, Field, Form, Problem, formatDate, localDay, textFrom } from "./ui";

interface PutAway {
  archived: { id: number; key: string; name: string; archived_at: string; role: Role }[];
  deleted: { id: number; key: string; name: string; deleted_at: string; deleted_by_name: string | null; kept_until: string }[];
}

const dayOf = (time: string) => formatDate(localDay(new Date(time)));

/** Shown in a project's settings. */
export function PutProjectAway({ onChanged }: { onChanged: () => Promise<void> }) {
  const { project, attempt } = useProject();
  const [isDeleting, setDeleting] = useState(false);
  return (
    <section>
      <h2>Put this project away</h2>
      <p className="muted">
        Archive a project that is finished. Everyone in it can still read it, but nothing in it can change, and it leaves the sidebar. You can bring it back at any time.
      </p>
      <div className="buttons">
        <button
          onClick={() =>
            attempt(async () => {
              await api("PUT", `/projects/${project.id}/archive`, { is_archived: true });
              await onChanged();
            })
          }
        >
          Archive this project
        </button>
        <button className="danger" onClick={() => setDeleting(true)}>
          Delete this project
        </button>
      </div>
      {isDeleting && (
        <Dialog title={`Delete ${project.name}?`} onClose={() => setDeleting(false)}>
          <Form
            submit="Delete this project"
            onCancel={() => setDeleting(false)}
            onSubmit={async (data) => {
              await api("POST", `/projects/${project.id}/delete`, { key: textFrom(data, "key") });
              await onChanged();
              navigate("/projects");
            }}
          >
            <p>
              Its work, pages, estimates, recorded time and files will disappear for everyone. Project admins can bring it back for 30 days. After that it is gone for good.
            </p>
            <Field label={`Type ${project.key} to confirm`}>
              <input name="key" required autoFocus autoComplete="off" />
            </Field>
          </Form>
        </Dialog>
      )}
    </section>
  );
}

/** Shown at the top of an archived project. */
export function ArchivedNotice({ onChanged }: { onChanged: () => Promise<void> }) {
  const { project, attempt } = useProject();
  return (
    <p className="notice">
      This project is archived. You can read everything in it, but nothing can change.
      {project.role === "admin" && (
        <button
          onClick={() =>
            attempt(async () => {
              await api("PUT", `/projects/${project.id}/archive`, { is_archived: false });
              await onChanged();
            })
          }
        >
          Bring it back
        </button>
      )}
    </p>
  );
}

export function PutAwayProjects({ onChanged }: { onChanged: () => Promise<void> }) {
  const [projects, setProjects] = useState<PutAway | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const reload = useCallback(async () => setProjects(await api("GET", "/projects/put-away")), []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  async function change(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
      await Promise.all([reload(), onChanged()]);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  if (!projects) return <Problem message={problem} />;
  return (
    <div className="page narrow">
      <h1>Archived projects</h1>
      <Problem message={problem} />
      <p className="muted">Finished projects that you can still read. Nothing in them changes until a project admin brings them back.</p>
      {projects.archived.length === 0 && <p>Nothing is archived. Project admins can archive a project at the end of its settings.</p>}
      <ul className="settings-list">
        {projects.archived.map((project) => (
          <li key={project.id}>
            <span className="grow">
              <Link href={`/p/${project.key}/overview`}>{project.name}</Link>
              <br />
              <small className="muted">Archived on {dayOf(project.archived_at)}</small>
            </span>
            {project.role === "admin" && (
              <button aria-label={`Bring back ${project.name}`} onClick={() => change(() => api("PUT", `/projects/${project.id}/archive`, { is_archived: false }))}>
                Bring back
              </button>
            )}
          </li>
        ))}
      </ul>
      {projects.deleted.length > 0 && (
        <section>
          <h2>Deleted projects</h2>
          <p className="muted">These are kept for 30 days, and then go for good.</p>
          <ul className="settings-list">
            {projects.deleted.map((project) => (
              <li key={project.id}>
                <span className="grow">
                  {project.name} ({project.key})
                  <br />
                  <small className="muted">
                    Deleted by {project.deleted_by_name ?? "someone"} on {dayOf(project.deleted_at)}. Kept until {formatDate(project.kept_until)}.
                  </small>
                </span>
                <button aria-label={`Restore ${project.name}`} onClick={() => change(() => api("POST", `/projects/${project.id}/restore`))}>
                  Restore
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
