// The bin: deleted work items, pages, comments and estimates, which can be restored for a while.

import { useCallback, useEffect, useState } from "react";
import { type ItemType, api, messageOf } from "./api";
import { useProject } from "./project";
import { Link } from "./router";
import { TYPE_NAMES } from "./type-icons";
import { ConfirmButton, Problem, formatDate, formatTime } from "./ui";

interface Deleted {
  kind: "item" | "page" | "comment" | "page_comment" | "estimate";
  id: number;
  /** For a comment, the start of what it says. */
  title: string;
  type: ItemType | null;
  /** Set for one of the project's own types. */
  type_name: string | null;
  /** The work item's number. For a comment, the number of the work item or the title of the page it is on. */
  key: string | null;
  deleted_by_name: string | null;
  deleted_at: string;
  kept_until: string;
}

function kindOf({ kind, type, type_name, key }: Deleted): string {
  if (kind === "item") return type_name ?? TYPE_NAMES[type!];
  return { page: "Wiki page", comment: `Comment on ${key}`, page_comment: `Comment on ${key}`, estimate: "Estimate" }[kind];
}

export function Bin() {
  const { project, isAdmin, refresh } = useProject();
  const [deleted, setDeleted] = useState<Deleted[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const reload = useCallback(async () => setDeleted(await api("GET", `/projects/${project.id}/bin`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  async function restore(thing: Deleted) {
    setProblem(null);
    setNotice(null);
    try {
      await api("POST", `/bin/${thing.kind}/${thing.id}/restore`);
      setNotice(`Restored ${nameOf(thing)}.`);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await Promise.all([reload(), refresh()]).catch(() => {});
  }

  return (
    <div className="page">
      <p>
        <Link href={`/p/${project.key}/settings`}>Settings</Link>
      </p>
      <h2>Bin</h2>
      <p className="muted">
        Deleted work items, wiki pages, comments and estimates stay here for 30 days, and then go for good.
        {!isAdmin && " You can see comments you wrote. Project admins can see everything."}
      </p>
      <Problem message={problem} />
      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}
      {deleted?.length === 0 && <p className="muted">The bin is empty.</p>}
      <ul className="rows bin">
        {deleted?.map((thing) => (
          <li key={`${thing.kind} ${thing.id}`}>
            <div className="grow">
              <div className="bin-title">
                {thing.kind === "item" && <span className="key">{thing.key}</span>} {thing.title}
              </div>
              <div className="muted">
                {kindOf(thing)}, deleted by {thing.deleted_by_name} on {formatTime(thing.deleted_at)}. Kept until {formatDate(thing.kept_until)}.
              </div>
            </div>
            <button aria-label={`Restore ${nameOf(thing)}`} onClick={() => restore(thing)}>
              Restore
            </button>
            <ConfirmButton
              label="Delete for good"
              question={`Delete ${nameOf(thing)} for good? This can't be undone.`}
              onConfirm={async () => {
                await api("DELETE", `/bin/${thing.kind}/${thing.id}`);
                setNotice(null);
                await reload();
              }}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

function nameOf({ kind, key, title }: Deleted): string {
  if (kind === "item") return key!;
  return kind === "comment" || kind === "page_comment" ? `the comment on ${key}` : title;
}
