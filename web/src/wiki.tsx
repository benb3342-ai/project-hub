import { useCallback, useEffect, useRef, useState } from "react";
import { type Attachment, type Named, api, messageOf } from "./api";
import { FileList, attachTo } from "./files";
import { FollowButton, FollowerNames, markRead } from "./inbox";
import { Markdown, type PageSummary } from "./markdown";
import { type PageComment, PageComments } from "./page-comments";
import { PageEditor } from "./page-editor";
import { PageChanges, type PageVersion } from "./page-changes";
import { PageContents } from "./page-contents";
import { PageStart, PageTemplateForm } from "./page-templates";
import { PageTree } from "./page-tree";
import { useProject } from "./project";
import { Link, navigate } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, formatTime, textFrom } from "./ui";

interface Page extends PageSummary {
  body: string;
  version: number;
  updated_by_name: string;
  attachments: Attachment[];
  followers: Named[];
  comments: PageComment[];
  is_unread: boolean;
  versions: PageVersion[];
}

/** Pages people were part-way through editing when they went to another screen, by page. */
const drafts = new Map<number, Draft>();

interface Draft {
  text: string;
  /** The version they started from, so that nobody else's changes are replaced. */
  version: number;
}

export function Wiki({ selected }: { selected: string }) {
  const { project, canEdit } = useProject();
  const [pages, setPages] = useState<PageSummary[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  /** Goes up when a page moves, so that the one being read finds out if it was that. */
  const [moves, setMoves] = useState(0);
  const [text, setText] = useState("");
  const [found, setFound] = useState<PageSummary[] | null>(null);
  const address = (id: number) => `/p/${project.key}/wiki/${id}`;

  const reload = useCallback(async () => setPages(await api("GET", `/projects/${project.id}/pages`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  useEffect(() => {
    if (!text.trim()) {
      setFound(null);
      return;
    }
    let current = true;
    const timer = setTimeout(async () => {
      const matches = await api<PageSummary[]>("GET", `/projects/${project.id}/pages?q=${encodeURIComponent(text)}`).catch(() => []);
      if (current) setFound(matches);
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [text, project.id]);

  if (!pages) return <Problem message={problem} />;
  const id = Number(selected) || pages.find((page) => page.parent_id === null)?.id;

  async function move(page: number, parent_id: number | null, before_id: number | null) {
    setProblem(null);
    try {
      await api("POST", `/pages/${page}/move`, { parent_id, before_id });
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    setMoves((count) => count + 1);
    await reload().catch(() => {});
  }

  return (
    <div className="wiki">
      <nav aria-label="Wiki pages">
        <input type="search" placeholder="Search the wiki" aria-label="Search the wiki" value={text} onChange={(event) => setText(event.target.value)} />
        {found ? (
          <ul>
            {found.length === 0 && <li className="muted">No pages match.</li>}
            {found.map((page) => (
              <li key={page.id}>
                <Link href={address(page.id)} aria-current={page.id === id ? "page" : undefined}>
                  {page.title}
                </Link>
              </li>
            ))}
          </ul>
        ) : (
          <PageTree pages={pages} currentId={id} address={address} onMove={canEdit ? move : undefined} />
        )}
        <Problem message={problem} />
        {canEdit && (
          <button className="quiet" onClick={() => setCreating(true)}>
            + New page
          </button>
        )}
      </nav>
      {id ? (
        <PageView key={id} id={id} pages={pages} moves={moves} onChanged={reload} />
      ) : (
        <p className="muted">The wiki is empty. {canEdit && "Create a page to start it."}</p>
      )}
      {creating && (
        <Dialog title="New page" onClose={() => setCreating(false)}>
          <Form
            submit="Create page"
            onCancel={() => setCreating(false)}
            onSubmit={async (data) => {
              const page = await api<{ id: number }>("POST", `/projects/${project.id}/pages`, {
                title: textFrom(data, "title"),
                body: textFrom(data, "body"),
                parent_id: Number(data.get("parent_id")) || null,
              });
              await reload();
              setCreating(false);
              navigate(address(page.id));
            }}
          >
            <Field label="Title">
              <input name="title" required maxLength={200} autoFocus />
            </Field>
            <Field label="Goes under">
              <ParentChoice pages={pages} value={null} />
            </Field>
            <PageStart />
          </Form>
        </Dialog>
      )}
    </div>
  );
}

function ParentChoice({ pages, value, not }: { pages: PageSummary[]; value: number | null; not?: number }) {
  return (
    <select name="parent_id" defaultValue={value ?? ""}>
      <option value="">Top level</option>
      {pages
        .filter((page) => page.id !== not)
        .map((page) => (
          <option key={page.id} value={page.id}>
            {page.title}
          </option>
        ))}
    </select>
  );
}

function PageView({ id, pages, moves, onChanged }: { id: number; pages: PageSummary[]; moves: number; onChanged: () => Promise<void> }) {
  const { project, account, canEdit, isAdmin } = useProject();
  const [page, setPage] = useState<Page | null>(null);
  const [draft, setDraft] = useState(drafts.get(id) ?? null);
  const editing = draft !== null;
  const [old, setOld] = useState<{ version: number; title: string; body: string } | null>(null);
  /** The later of two versions being compared. */
  const [compared, setCompared] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isTemplating, setTemplating] = useState(false);
  const text = useRef<HTMLDivElement>(null);

  const reload = useCallback(async () => setPage(await api<Page>("GET", `/pages/${id}`)), [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, moves]);

  const isUnread = page?.is_unread;
  useEffect(() => {
    if (isUnread) void markRead({ page_id: id }).catch(() => {});
  }, [id, isUnread]);

  // Ask before closing the tab part-way through an edit.
  useEffect(() => {
    if (!editing) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [editing]);

  if (!page) return <Problem message={problem} />;

  function keep(next: Draft | null) {
    setDraft(next);
    if (next) drafts.set(id, next);
    else drafts.delete(id);
  }

  async function save(version: number, fields: { title: string; body: string; parent_id: number | null }) {
    await api("PATCH", `/pages/${id}`, { ...fields, version });
    await Promise.all([reload(), onChanged()]);
  }

  if (draft) {
    return (
      <article>
        <Form
          submit="Save page"
          onCancel={() => {
            keep(null);
            // Files added along the way stay with the page.
            void reload().catch(() => {});
          }}
          onSubmit={async (data) => {
            await save(draft.version, { title: textFrom(data, "title"), body: draft.text, parent_id: Number(data.get("parent_id")) || null });
            keep(null);
          }}
        >
          <div className="pair">
            <Field label="Title">
              <input name="title" required maxLength={200} defaultValue={page.title} />
            </Field>
            <Field label="Goes under">
              <ParentChoice pages={pages} value={page.parent_id} not={id} />
            </Field>
          </div>
          <PageEditor text={draft.text} pages={pages} onChange={(text) => keep({ ...draft, text })} onAttach={(file) => attachTo(`/pages/${id}`, file)} />
        </Form>
      </article>
    );
  }

  return (
    <article>
      <header className="page-header">
        <h2>{page.title}</h2>
        <span className="space" />
        <FollowButton path={`/pages/${id}`} followers={page.followers} accountId={account.id} onChanged={reload} />
        {canEdit && <button onClick={() => keep({ text: page.body, version: page.version })}>Edit</button>}
        {canEdit && <button onClick={() => setTemplating(true)}>Save as template</button>}
        {isAdmin && (
          <ConfirmButton
            label="Delete"
            question={`Delete "${page.title}" with its files and all its versions? It goes to the bin for 30 days. Pages under it show at the top level unless it is restored.`}
            onConfirm={async () => {
              await api("DELETE", `/pages/${id}`);
              await onChanged();
              navigate(`/p/${project.key}/wiki`);
            }}
          />
        )}
      </header>
      <p className="muted">
        Last changed by {page.updated_by_name}, {formatTime(page.updated_at)}
      </p>
      <PageContents text={text} body={page.body} />
      <div ref={text}>{page.body ? <Markdown text={page.body} pages={pages} isPage /> : <p className="muted">This page is empty.</p>}</div>
      {page.attachments.length > 0 && (
        <>
          <h3>Files</h3>
          <FileList
            files={page.attachments}
            warningFor={(file) =>
              new RegExp(`/api/attachments/${file.id}\\b`).test(page.body) ? "It is used on this page, and will be missing there." : "Earlier versions of this page may still use it."
            }
            onDelete={async (file) => {
              await api("DELETE", `/attachments/${file.id}`);
              await reload();
            }}
          />
        </>
      )}
      <PageComments pageId={id} comments={page.comments} text={text} version={page.version} pages={pages} onChanged={reload} />
      <FollowerNames followers={page.followers} />
      {isTemplating && <PageTemplateForm name={page.title.slice(0, 50)} body={page.body} onClose={() => setTemplating(false)} />}
      <details className="versions">
        <summary>Versions ({page.versions.length})</summary>
        <ul className="activity">
          {page.versions.map((entry) => (
            <li key={entry.version}>
              <button className="quiet" onClick={async () => setOld(await api("GET", `/pages/${id}/versions/${entry.version}`))}>
                Version {entry.version}
              </button>{" "}
              {entry.user_name} <time className="muted">{formatTime(entry.created_at)}</time>{" "}
              {entry.version > 1 && (
                <button className="quiet" aria-label={`What changed in version ${entry.version}`} onClick={() => setCompared(entry.version)}>
                  What changed
                </button>
              )}
            </li>
          ))}
        </ul>
      </details>
      {compared && <PageChanges pageId={id} versions={page.versions} latest={compared} onClose={() => setCompared(null)} />}
      {old && (
        <Dialog title={`Version ${old.version}: ${old.title}`} onClose={() => setOld(null)}>
          <div className="old-version">
            <Markdown text={old.body} pages={pages} isPage />
          </div>
          {canEdit && old.version !== page.version ? (
            <Form
              submit="Bring this version back"
              onCancel={() => setOld(null)}
              onSubmit={async () => {
                await save(page.version, { title: old.title, body: old.body, parent_id: page.parent_id });
                setOld(null);
              }}
            >
              <p className="muted">This saves it as a new version, so nothing is lost.</p>
            </Form>
          ) : (
            <button onClick={() => setOld(null)}>Close</button>
          )}
        </Dialog>
      )}
    </article>
  );
}
