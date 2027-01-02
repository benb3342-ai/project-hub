import { useEffect, useState } from "react";
import { type Activity, type Priority, api, messageOf } from "./api";
import { Link } from "./router";
import { PriorityIcon, Problem, addressOf, count, describe, formatShortDate, formatTime, today } from "./ui";
import { TypeIcon, type TypeLook } from "./type-icons";

interface HomeData {
  assigned: (TypeLook & {
    key: string;
    title: string;
    priority: Priority;
    due_date: string | null;
    project_name: string;
    state_name: string;
    /** Whether it is assigned to someone else, and this person is helping. */
    is_helping: boolean;
  })[];
  /** Sent to administrators when the last backup failed. */
  backup_problem: string | null;
  /** Sent to administrators when emails aren't getting through. */
  mail_problem: string | null;
  /** Projects where people have asked for work and nobody has decided yet. */
  requests: { key: string; name: string; waiting: number }[];
  activity: (Activity & { key: string; title: string })[];
}

export function Home({ hasProjects, onCreate }: { hasProjects: boolean; onCreate: () => void }) {
  const [data, setData] = useState<HomeData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    api<HomeData>("GET", "/home").then(setData, (cause) => setProblem(messageOf(cause)));
  }, []);

  if (!data) return <Problem message={problem} />;
  return (
    <div className="page">
      <h1>Home</h1>
      {data.backup_problem && (
        <p className="problem" role="alert">
          The last backup couldn't be made: {data.backup_problem} <Link href="/admin">Open Admin</Link>
        </p>
      )}
      {data.mail_problem && (
        <p className="problem" role="alert">
          Emails aren't being sent: {data.mail_problem} <Link href="/admin">Open Admin</Link>
        </p>
      )}
      {!hasProjects && (
        <section className="empty">
          <p>You aren't in any projects yet. Create one, or ask a project admin to add you to theirs.</p>
          <button className="primary" onClick={onCreate}>
            Create a project
          </button>
        </section>
      )}
      {data.requests.map(({ key, name, waiting }) => (
        <p key={key} className="notice">
          <Link href={`/p/${key}/requests`}>{count(waiting, "request")}</Link> {waiting === 1 ? "is" : "are"} waiting for an answer in {name}.
        </p>
      ))}
      <div className="home-columns">
        <section>
          <h2>Assigned to you</h2>
          {data.assigned.length === 0 && <p className="muted">Nothing is assigned to you.</p>}
          <ul className="rows">
            {data.assigned.map((item) => (
              <li key={item.key}>
                <Link className="row" href={addressOf(item.key)}>
                  <TypeIcon {...item} />
                  <span className="key">{item.key}</span>
                  <span className="title">{item.title}</span>
                  {item.is_helping && <span className="tag">Helping</span>}
                  <PriorityIcon priority={item.priority} />
                  {item.due_date && (
                    <span className={item.due_date < today() ? "overdue" : "muted"}>Due {formatShortDate(item.due_date)}</span>
                  )}
                  <span className="tag">{item.state_name}</span>
                </Link>
              </li>
            ))}
          </ul>
        </section>
        <section>
          <h2>Recent activity</h2>
          {data.activity.length === 0 && <p className="muted">Changes to work items will appear here.</p>}
          <ul className="activity">
            {data.activity.map((entry) => (
              <li key={entry.id}>
                <Link href={addressOf(entry.key)}>
                  {entry.key} {entry.title}
                </Link>
                <div>
                  <strong>{entry.user_name}</strong> {describe(entry)} <time className="muted">{formatTime(entry.created_at)}</time>
                </div>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </div>
  );
}
