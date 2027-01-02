// What goes out together and when, with notes to go with it, and the modules that the product is made of.

import { useCallback, useEffect, useState } from "react";
import { type Item, type Module, type Release, api, messageOf, saveFile } from "./api";
import { assignableTo, typeOf, typesIn } from "./choices";
import { Markdown, type PageSummary } from "./markdown";
import { type Progress, progressWords, useProgress } from "./milestones";
import { ItemIcon, useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { TextBox } from "./text-box";
import { Avatar, ConfirmButton, Dialog, Field, Form, Problem, count, formatDate, textFrom, today } from "./ui";

export function Releases({ screen }: { screen: string }) {
  const { project } = useProject();
  const release = project.releases.find((other) => other.id === Number(screen));
  if (release) return <ReleasePage key={release.id} release={release} />;
  const isModules = screen === "modules";
  return (
    <div className="page">
      <nav className="tabs sprint-screens" aria-label="Releases">
        <Link href={`/p/${project.key}/releases`} aria-current={isModules ? undefined : "page"}>
          Releases
        </Link>
        <Link href={`/p/${project.key}/releases/modules`} aria-current={isModules ? "page" : undefined}>
          Modules
        </Link>
      </nav>
      {isModules ? <ModuleList /> : <ReleaseList />}
    </div>
  );
}

function Bar({ progress, of }: { progress: Progress; of: string }) {
  const total = progress.done + progress.left.length;
  return total > 0 ? <progress max={total} value={progress.done} aria-label={`Progress of ${of}`} /> : null;
}

function When({ release }: { release: Release }) {
  if (release.released_on) return <span className="muted">Released {formatDate(release.released_on)}</span>;
  if (!release.date) return <span className="muted">No date yet</span>;
  return <span className={release.date < today() ? "overdue" : "muted"}>Due {formatDate(release.date)}</span>;
}

function ReleaseList() {
  const { project, canEdit } = useProject();
  const progressOf = useProgress("release_id");
  const [isAdding, setAdding] = useState(false);
  const list = (releases: Release[], label: string) => (
    <ul className="rows" aria-label={label}>
      {releases.map((release) => {
        const progress = progressOf(release);
        return (
          <li key={release.id}>
            <Link className="row progress-row" href={`/p/${project.key}/releases/${release.id}`}>
              <strong className="title">{release.name}</strong>
              <When release={release} />
              <Bar progress={progress} of={release.name} />
              <span className="muted">{progressWords(progress)}</span>
              {progress.late.length > 0 && !release.released_on && <span className="overdue">{count(progress.late.length, "work item")} planned after it</span>}
            </Link>
          </li>
        );
      })}
    </ul>
  );
  const coming = project.releases.filter((release) => !release.released_on);
  const out = project.releases.filter((release) => release.released_on);
  return (
    <>
      <div className="toolbar">
        <h2>Coming up</h2>
        {canEdit && <button onClick={() => setAdding(true)}>Add release</button>}
      </div>
      {coming.length === 0 && (
        <p className="muted explanation">
          Nothing is planned. A release is a set of work that goes out together, such as version 2.0 or the March upgrade. Add one, then choose it on the work that
          belongs in it.
        </p>
      )}
      {list(coming, "Coming up")}
      {out.length > 0 && (
        <section>
          <h2>Released</h2>
          {list(out, "Released")}
        </section>
      )}
      {isAdding && <ReleaseForm release={null} onClose={() => setAdding(false)} />}
    </>
  );
}

function ReleaseForm({ release, onClose }: { release: Release | null; onClose: () => void }) {
  const { project, refresh } = useProject();
  return (
    <Dialog title={release ? "Edit release" : "Add release"} onClose={onClose}>
      <Form
        submit={release ? "Save" : "Add release"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = { name: textFrom(data, "name"), date: textFrom(data, "date") || null };
          await (release ? api("PATCH", `/releases/${release.id}`, fields) : api("POST", `/projects/${project.id}/releases`, fields));
          await refresh();
          onClose();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={release?.name} placeholder="2.0" />
        </Field>
        <Field label="Date" hint="When it should go out. You can leave this for later.">
          <input name="date" type="date" defaultValue={release?.date ?? ""} />
        </Field>
      </Form>
      {release && (
        <ConfirmButton
          label="Delete release"
          question={`Delete ${release.name} and its notes? The work in it stays.`}
          onConfirm={async () => {
            await api("DELETE", `/releases/${release.id}`);
            navigate(`/p/${project.key}/releases`);
            await refresh();
          }}
        />
      )}
    </Dialog>
  );
}

function WorkList({ items, label }: { items: Item[]; label: string }) {
  const { stateOf } = useProject();
  return (
    <ul className="rows" aria-label={label}>
      {items.map((item) => (
        <li key={item.id}>
          <Link className="row" href={withItem(item.key)}>
            <ItemIcon item={item} />
            <span className="key">{item.key}</span>
            <span className="title">{item.title}</span>
            {item.due_date && <span className="muted">Due {formatDate(item.due_date)}</span>}
            <span className="tag">{stateOf(item)?.name}</span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

/** A name's words, with anything that Markdown would take as formatting left as it is. */
const asWritten = (text: string) => text.replace(/[\\`*_[\]<>]/g, "\\$&");

function ReleasePage({ release }: { release: Release }) {
  const { project, canEdit, stateOf, attempt, refresh } = useProject();
  const progress = useProgress("release_id")(release);
  const [notes, setNotes] = useState<string | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [pages, setPages] = useState<PageSummary[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<"edit" | "ship" | null>(null);
  const reload = useCallback(async () => setNotes((await api<{ notes: string }>("GET", `/releases/${release.id}`)).notes), [release.id]);
  useEffect(() => {
    reload().catch((cause) => setProblem(messageOf(cause)));
    void api<PageSummary[]>("GET", `/projects/${project.id}/pages`).then(setPages, () => {});
  }, [reload, project.id]);

  const isDone = (item: Item) => stateOf(item)?.category === "done";
  const finished = progress.all.filter(isDone);

  /** Lists what is finished by its type. What is inside finished work goes without saying, and private work is left out. */
  function written(): string {
    const isListed = new Set(finished.filter((item) => !item.is_private).map((item) => item.id));
    const listed = finished.filter((item) => isListed.has(item.id) && !isListed.has(item.parent_id ?? 0));
    const sections = typesIn(project).flatMap((type) => {
      const own = listed.filter((item) => typeOf(item, project).key === type.key);
      const heading = { bug: "Fixed", feature: "New", story: "New and improved", epic: "Highlights", task: "Also done" }[type.key] ?? type.name;
      return own.length > 0 ? [`## ${heading}\n\n${own.map((item) => `- ${asWritten(item.title)} (${item.key})`).join("\n")}`] : [];
    });
    return sections.join("\n\n");
  }

  const title = `${project.name} ${release.name}`;
  async function makePage() {
    const { id } = await api<{ id: number }>("POST", `/projects/${project.id}/pages`, { title: `${release.name} release notes`, body: notes });
    navigate(`/p/${project.key}/wiki/${id}`);
  }

  return (
    <div className="page">
      <p>
        <Link href={`/p/${project.key}/releases`}>All releases</Link>
      </p>
      <div className="page-header">
        <h2>{release.name}</h2>
        <When release={release} />
        <Bar progress={progress} of={release.name} />
        <span className="muted">{progressWords(progress)}</span>
        {canEdit && <button onClick={() => setOpen("edit")}>Edit</button>}
        {canEdit && !release.released_on && (
          <button className="primary" onClick={() => setOpen("ship")}>
            Mark as released
          </button>
        )}
        {canEdit && release.released_on && (
          <ConfirmButton
            label="Not released after all"
            question={`Put ${release.name} back among the releases that are coming up? Work that moved to another release stays there.`}
            isSafe
            onConfirm={async () => {
              await api("PATCH", `/releases/${release.id}`, { released_on: null });
              await refresh();
            }}
          />
        )}
      </div>
      <Problem message={problem} />

      <section>
        <div className="section-title">
          <h2>Release notes</h2>
          {canEdit && draft === null && notes !== null && (
            <button className="quiet" aria-label="Edit release notes" onClick={() => setDraft(notes)}>
              {notes ? "Edit" : "Write"}
            </button>
          )}
        </div>
        {draft !== null ? (
          <Form
            submit="Save notes"
            onCancel={() => setDraft(null)}
            onSubmit={async () => {
              await api("PATCH", `/releases/${release.id}`, { notes: draft });
              await reload();
              setDraft(null);
            }}
          >
            <TextBox aria-label="Release notes" rows={12} autoFocus value={draft} onChange={(event) => setDraft(event.target.value)} />
            <div>
              <button type="button" disabled={finished.length === 0} onClick={() => setDraft([draft.trim(), written()].filter(Boolean).join("\n\n"))}>
                Add the finished work
              </button>
            </div>
          </Form>
        ) : notes ? (
          <>
            <Markdown text={notes} pages={pages} />
            <div className="buttons">
              <button onClick={() => saveFile(new Blob([`# ${title}\n\n${notes}\n`], { type: "text/markdown" }), `${title} release notes.md`)}>Download</button>
              {canEdit && <button onClick={() => attempt(makePage)}>Copy to the wiki</button>}
            </div>
          </>
        ) : (
          <p className="muted">There are no notes yet.{canEdit && " They can start from a list of the finished work."}</p>
        )}
      </section>

      {progress.left.length > 0 && (
        <section>
          <h2>Not finished</h2>
          <WorkList items={progress.left} label="Not finished" />
        </section>
      )}
      {finished.length > 0 && (
        <section>
          <h2>Finished</h2>
          <WorkList items={finished} label="Finished" />
        </section>
      )}
      {progress.all.length === 0 && (
        <p className="muted explanation">
          To put work in this release, open it and choose {release.name} under Release, or tick several in the table and change them together. An epic or other parent brings
          everything inside it.
        </p>
      )}
      {open === "edit" && <ReleaseForm release={release} onClose={() => setOpen(null)} />}
      {open === "ship" && <Ship release={release} left={progress.left.length} onClose={() => setOpen(null)} />}
    </div>
  );
}

function Ship({ release, left, onClose }: { release: Release; left: number; onClose: () => void }) {
  const { project, refresh } = useProject();
  const others = project.releases.filter((other) => !other.released_on && other.id !== release.id);
  return (
    <Dialog title={`Mark ${release.name} as released`} onClose={onClose}>
      <Form
        submit="Mark as released"
        onCancel={onClose}
        onSubmit={async (data) => {
          await api("POST", `/releases/${release.id}/ship`, { released_on: textFrom(data, "released_on"), move_to: Number(data.get("move_to")) || null });
          await refresh();
          onClose();
        }}
      >
        <Field label="Released on">
          <input name="released_on" type="date" required defaultValue={today()} />
        </Field>
        {left > 0 && (
          <Field label={`Move the ${count(left, "unfinished work item")} to`}>
            <select name="move_to">
              {others.map((other) => (
                <option key={other.id} value={other.id}>
                  {other.name}
                </option>
              ))}
              <option value="">No release</option>
            </select>
          </Field>
        )}
      </Form>
    </Dialog>
  );
}

// Modules

function ModuleList() {
  const { project, canEdit, setFilters } = useProject();
  const progressOf = useProgress("module_id");
  const [editing, setEditing] = useState<Module | "new" | null>(null);
  function show(module: Module) {
    setFilters({ text: "", rules: [{ field: "module", is_not: false, values: [String(module.id)] }] });
    navigate(`/p/${project.key}/table`);
  }
  return (
    <>
      <div className="toolbar">
        <h2>Modules</h2>
        {canEdit && <button onClick={() => setEditing("new")}>Add module</button>}
      </div>
      {project.modules.length === 0 && (
        <p className="muted explanation">
          Modules are the parts your product or site is made of, such as Billing, the mobile app or the second floor. Each piece of work can belong to one, so you can see how
          each part is getting on.
        </p>
      )}
      <ul className="rows" aria-label="Modules">
        {project.modules.map((module) => {
          const progress = progressOf(module);
          return (
            <li key={module.id} className="row progress-row">
              <span className="title">
                <strong>{module.name}</strong>
                {module.description && <span className="muted"> {module.description}</span>}
              </span>
              {module.lead_name && <Avatar name={module.lead_name} />}
              <Bar progress={progress} of={module.name} />
              <span className="muted">{progressWords(progress)}</span>
              <button aria-label={`Show the work in ${module.name}`} onClick={() => show(module)}>
                Show work
              </button>
              {canEdit && (
                <button aria-label={`Edit ${module.name}`} onClick={() => setEditing(module)}>
                  Edit
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {editing && <ModuleForm module={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
    </>
  );
}

function ModuleForm({ module, onClose }: { module: Module | null; onClose: () => void }) {
  const { project, refresh } = useProject();
  return (
    <Dialog title={module ? "Edit module" : "Add module"} onClose={onClose}>
      <Form
        submit={module ? "Save" : "Add module"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = { name: textFrom(data, "name"), description: textFrom(data, "description"), lead_id: Number(data.get("lead_id")) || null };
          await (module ? api("PUT", `/modules/${module.id}`, fields) : api("POST", `/projects/${project.id}/modules`, fields));
          await refresh();
          onClose();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={module?.name} />
        </Field>
        <Field label="What it covers">
          <textarea name="description" rows={3} maxLength={2000} defaultValue={module?.description} />
        </Field>
        <Field label="Looked after by">
          <select name="lead_id" defaultValue={module?.lead_id ?? ""}>
            <option value="">Nobody in particular</option>
            {assignableTo(project).map((member) => (
              <option key={member.id} value={member.id}>
                {member.name}
              </option>
            ))}
          </select>
        </Field>
      </Form>
      {module && (
        <ConfirmButton
          label="Delete module"
          question={`Delete ${module.name}? The work in it stays.`}
          onConfirm={async () => {
            await api("DELETE", `/modules/${module.id}`);
            await refresh();
            onClose();
          }}
        />
      )}
    </Dialog>
  );
}
