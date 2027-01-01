// The inbox, the count beside its name, and the button for following something.

import { useCallback, useEffect, useState } from "react";
import { type Activity, type ItemType, type Named, api, messageOf } from "./api";
import { Preview } from "./markdown";
import { Link } from "./router";
import { TypeIcon, type TypeLook } from "./type-icons";
import { Problem, describe, formatDate, formatTime } from "./ui";

/** How often to look for news. */
const REFRESH_EVERY = 20_000;
/** How many entries to show for each work item or page before saying how many more there are. */
const SHOWN = 3;

interface Notification extends Pick<Activity, "old_value" | "new_value">, Omit<TypeLook, "type"> {
  id: number;
  kind: "assigned" | "mentioned" | "commented" | "changed" | "due";
  is_read: boolean;
  created_at: string;
  due_date: string | null;
  /** Each notification is about a work item or a wiki page, so one of these is empty. */
  item_id: number | null;
  page_id: number | null;
  project_key: string;
  item_key: string | null;
  item_type: ItemType | null;
  title: string;
  user_name: string | null;
  /** What made the change, when it wasn't a person. */
  made_by: string | null;
  field: string | null;
  comment: string | null;
}

/** How many work items and pages have something new. Kept up to date, and shown in the browser tab too. */
export function useUnreadCount(): number {
  const [unread, setUnread] = useState(0);
  useEffect(() => {
    const refresh = () => {
      if (!document.hidden) void api<{ unread: number }>("GET", "/notifications/count").then((found) => setUnread(found.unread), () => {});
    };
    refresh();
    const timer = setInterval(refresh, REFRESH_EVERY);
    window.addEventListener("inbox-read", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      window.removeEventListener("inbox-read", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);
  useEffect(() => {
    document.title = unread ? `(${unread}) Project Hub` : "Project Hub";
    return () => void (document.title = "Project Hub");
  }, [unread]);
  return unread;
}

/** Marks one work item, one page or (for an empty object) everything as read. */
export async function markRead(what: { item_id?: number | null; page_id?: number | null }) {
  await api("POST", "/notifications/read", what);
  window.dispatchEvent(new Event("inbox-read"));
}

export function Inbox({ unread }: { unread: number }) {
  const [onlyUnread, setOnlyUnread] = useState(true);
  const [entries, setEntries] = useState<Notification[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const reload = useCallback(async () => {
    try {
      setEntries(await api("GET", `/notifications?unread=${onlyUnread}`));
      setProblem(null);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }, [onlyUnread]);
  useEffect(() => void reload(), [reload, unread]);

  async function read(what: Parameters<typeof markRead>[0]) {
    try {
      await markRead(what);
      await reload();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  // Everything about one work item or page goes together, with the latest news first.
  const groups = new Map<string, Notification[]>();
  for (const entry of entries ?? []) {
    const about = entry.item_id ? `item ${entry.item_id}` : `page ${entry.page_id}`;
    groups.set(about, [...(groups.get(about) ?? []), entry]);
  }

  return (
    <div className="page narrow">
      <div className="toolbar">
        <h1>Inbox</h1>
        <div className="segments" role="group" aria-label="Show">
          <button aria-pressed={onlyUnread} onClick={() => setOnlyUnread(true)}>
            Unread
          </button>
          <button aria-pressed={!onlyUnread} onClick={() => setOnlyUnread(false)}>
            All
          </button>
        </div>
        <span className="space" />
        {unread > 0 && <button onClick={() => read({})}>Mark all as read</button>}
      </div>
      <Problem message={problem} />
      {entries && groups.size === 0 && (
        <div className="empty">
          <p>{onlyUnread ? "You're up to date." : "Nothing yet."}</p>
          <p className="muted">You'll hear about work you're assigned, mentioned in or following, and when it's nearly due.</p>
        </div>
      )}
      <ul className="rows inbox">
        {[...groups].map(([about, group]) => (
          <Group key={about} entries={group} onRead={() => read({ item_id: group[0]!.item_id, page_id: group[0]!.page_id })} />
        ))}
      </ul>
    </div>
  );
}

function Group({ entries, onRead }: { entries: Notification[]; onRead: () => void }) {
  const first = entries[0]!;
  const isUnread = entries.some((entry) => !entry.is_read);
  const address = first.item_key ? `/p/${first.project_key}/board?item=${first.item_key}` : `/p/${first.project_key}/wiki/${first.page_id}`;
  return (
    <li className={isUnread ? "unread" : undefined}>
      <header>
        {first.item_type && <TypeIcon {...first} type={first.item_type} />}
        <span className="key">{first.item_key ?? `${first.project_key} wiki`}</span>
        <Link className="title" href={address}>
          {first.title}
        </Link>
        {isUnread && (
          <button className="quiet" aria-label={`Mark ${first.title} as read`} onClick={onRead}>
            Mark as read
          </button>
        )}
      </header>
      <ul className="activity">
        {entries.slice(0, SHOWN).map((entry) => (
          <li key={entry.id}>
            <Words entry={entry} /> <time className="muted">{formatTime(entry.created_at)}</time>
            {entry.comment && <blockquote><Preview text={entry.comment} /></blockquote>}
          </li>
        ))}
        {entries.length > SHOWN && <li className="muted">and {entries.length - SHOWN} earlier</li>}
      </ul>
    </li>
  );
}

function Words({ entry }: { entry: Notification }) {
  if (entry.kind === "due") return <>This is due on {formatDate(entry.due_date!)}</>;
  const what = {
    assigned: "assigned this to you",
    mentioned: "mentioned you",
    commented: "commented",
    changed: entry.field ? describe({ ...entry, field: entry.field }) : "edited this page",
  }[entry.kind];
  return (
    <>
      <strong>{entry.made_by ?? entry.user_name}</strong> {what}
    </>
  );
}

/** Follows or stops following a work item or page, whose address in the API is `path`. */
export function FollowButton(props: { path: string; followers: Named[]; accountId: number; onChanged: () => Promise<unknown> }) {
  const [problem, setProblem] = useState<string | null>(null);
  const isFollowing = props.followers.some((person) => person.id === props.accountId);

  async function change() {
    try {
      await api(isFollowing ? "DELETE" : "PUT", `${props.path}/follow`);
      await props.onChanged();
      setProblem(null);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }

  return (
    <button
      className="follow"
      aria-pressed={isFollowing}
      title={problem ?? (isFollowing ? "You hear about changes. Press to stop." : "Hear about comments and changes in your inbox")}
      onClick={change}
    >
      {problem ? "Try again" : isFollowing ? "Following" : "Follow"}
    </button>
  );
}

export function FollowerNames({ followers }: { followers: Named[] }) {
  if (followers.length === 0) return null;
  return <p className="muted">Followed by {new Intl.ListFormat("en-GB").format(followers.map((person) => person.name))}</p>;
}
