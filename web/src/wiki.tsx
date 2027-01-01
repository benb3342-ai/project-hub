import { type ChangeEvent, useCallback, useEffect, useRef, useState } from "react";
import { ApiError, type Attachment, type Named, api, messageOf } from "./api";
import { FileList, attachTo } from "./files";
import { FollowButton, FollowerNames, markRead } from "./inbox";
import { Markdown, type PageSummary } from "./markdown";
import { type PageComment, PageComments } from "./page-comments";
import { type DraftStatus, type SavedDraft, usePageDraft } from "./page-draft";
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
  /** What this person has written and not saved. */
  draft: SavedDraft | null;
  is_unread: boolean;
  versions: PageVersion[];
}

const DRAFT_WORDS: Record<DraftStatus, string> = {
  unchanged: "Your draft saves itself as you type. Nobody else sees it until you save the page.",
  waiting: "Saving your draft…",
  saved: "Your draft is saved. Nobody else sees it until you save the page.",
  failed: "Your draft couldn't be saved. Trying again shortly.",
};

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

/** Which page another goes under. Leave `onChange` out to read it from the form instead. */
function ParentChoice({ pages, value, not, onChange }: { pages: PageSummary[]; value: number | null; not?: number; onChange?: (id: number | null) => void }) {
  const given = onChange ? { value: value ?? "", onChange: (event: ChangeEvent<HTMLSelectElement>) => onChange(Number(event.target.value) || null) } : { defaultValue: value ?? "" };
  return (
    <select name="parent_id" {...given}>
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
  const writing = usePageDraft(id, account.id);
  const { draft } = writing;
  const [isDiscarding, setDiscarding] = useState(false);
  const [old, setOld] = useState<{ version: number; title: string; body: string } | null>(null);
  /** Two versions being compared. */
  const [compared, setCompared] = useState<[number, number] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isTemplating, setTemplating] = useState(false);
  const text = useRef<HTMLDivElement>(null);

  const reload = useCallback(async () => setPage(await api<Page>("GET", `/pages/${id}`)), [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, moves]);

  const isUnread = page?.is_unread;
  useEffect(() => {
    if (isUnread) void markRead({ page_id: id }).catch(() => {});
  }, [id, isUnread]);

  if (!page) return <Problem message={problem} />;
  const changes = compared && <PageChanges pageId={id} versions={page.versions} first={compared} onClose={() => setCompared(null)} />;

  async function save(version: number, fields: { title: string; body: string; parent_id: number | null }) {
    await api("PATCH", `/pages/${id}`, { ...fields, version });
    await Promise.all([reload(), onChanged()]);
  }

  function edit() {
    const { title, body, parent_id, version } = page!.draft ?? page!;
    writing.start({ title, body, parent_id, version });
  }

  async function discard() {
    await writing.pause();
    await api("DELETE", `/pages/${id}/draft`);
    writing.close();
    // Files added along the way stay with the page.
    await reload();
  }

  if (draft) {
    const isChanged = draft.body !== page.body || draft.title !== page.title || draft.parent_id !== page.parent_id;
    const isBehind = page.version > draft.version;
    return (
      <article>
        {isBehind && (
          <div className="notice">
            <p>
              {page.updated_by_name} changed this page after you started writing. If you save, yours goes in place of theirs, which stays under
              Versions.
            </p>
            <button onClick={() => setCompared([draft.version, page.version])}>See what they changed</button>
          </div>
        )}
        <Form
          submit={isBehind ? "Save mine in place of theirs" : "Save page"}
          onCancel={() => (isChanged ? setDiscarding(true) : void discard().catch((cause) => setProblem(messageOf(cause))))}
          onSubmit={async () => {
            await writing.pause();
            try {
              await save(isBehind ? page.version : draft.version, draft);
            } catch (cause) {
              // Shows what has happened to the page since.
              if (cause instanceof ApiError && cause.status === 409) await reload();
              throw cause;
            }
            writing.close();
          }}
        >
          <div className="pair">
            <Field label="Title">
              <input name="title" required maxLength={200} value={draft.title} onChange={(event) => writing.change({ ...draft, title: event.target.value })} />
            </Field>
            <Field label="Goes under">
              <ParentChoice
                pages={pages}
                value={draft.parent_id}
                not={id}
                onChange={(parent_id) => writing.change({ ...draft, parent_id })}
              />
            </Field>
          </div>
          <PageEditor text={draft.body} pages={pages} onChange={(body) => writing.change({ ...draft, body })} onAttach={(file) => attachTo(`/pages/${id}`, file)} />
          <p className="muted" role="status">
            {DRAFT_WORDS[writing.status]}
          </p>
        </Form>
        <Problem message={problem} />
        {isDiscarding && (
          <Dialog title="Throw away your changes?" onClose={() => setDiscarding(false)}>
            <Form
              submit="Throw away"
              cancel="Keep writing"
              onCancel={() => setDiscarding(false)}
              onSubmit={async () => {
                await discard();
                setDiscarding(false);
              }}
            >
              <p>The page goes back to how it was last saved.</p>
            </Form>
          </Dialog>
        )}
        {changes}
      </article>
    );
  }

  return (
    <article>
      <header className="page-header">
        <h2>{page.title}</h2>
        <span className="space" />
        <FollowButton path={`/pages/${id}`} followers={page.followers} accountId={account.id} onChanged={reload} />
        {canEdit && <button onClick={edit}>{page.draft ? "Carry on writing" : "Edit"}</button>}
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
      {canEdit && page.draft && (
        <p className="notice">You started changing this page on {formatTime(page.draft.saved_at)} and haven't saved it. Only you can see that.</p>
      )}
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
                <button className="quiet" aria-label={`What changed in version ${entry.version}`} onClick={() => setCompared([entry.version - 1, entry.version])}>
                  What changed
                </button>
              )}
            </li>
          ))}
        </ul>
      </details>
      {changes}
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
