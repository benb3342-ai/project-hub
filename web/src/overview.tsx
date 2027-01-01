// A project on one page: what it is for, how far along it is, the dates that matter, who is in it, and useful links.

import { type ReactNode, useEffect, useState } from "react";
import { type Item, type ProjectLink, type Role, type StatusReportSummary, api } from "./api";
import { Markdown } from "./markdown";
import { progressWords, useProgress } from "./milestones";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { sprintName } from "./sprints";
import { HealthBadge } from "./status-reports";
import { Avatar, ConfirmButton, Dialog, Field, Form, formatDate, textFrom, today } from "./ui";

const ROLE_WORDS: Record<Role, string> = { admin: "Admin", member: "Member", viewer: "Viewer" };

interface Tally {
  done: number;
  started: number;
  waiting: number;
}

function Bar({ tally: { done, started, waiting }, label }: { tally: Tally; label: string }) {
  const total = done + started + waiting;
  const words = `${done} of ${total} done, and ${started} in progress`;
  return (
    <div className="overview-bar" role="img" aria-label={`${label}: ${words}`} title={words}>
      {done > 0 && <span className="done" style={{ flexGrow: done }} />}
      {started > 0 && <span className="started" style={{ flexGrow: started }} />}
      {waiting > 0 && <span style={{ flexGrow: waiting }} />}
    </div>
  );
}

export function Overview() {
  const { project, canEdit, isAdmin } = useProject();
  return (
    <div className="page overview">
      <div>
        <section>
          <h2>About</h2>
          {project.description ? <Markdown text={project.description} pages={[]} /> : <p className="muted">Nobody has said what this project is for yet.</p>}
          {isAdmin && (
            <p>
              <Link href={`/p/${project.key}/settings`}>{project.description ? "Change this in Settings" : "Describe it in Settings"}</Link>
            </p>
          )}
        </section>
        <Progress />
      </div>
      <div>
        <KeyDates />
        <section>
          <h2>People</h2>
          <ul className="overview-people">
            {project.members
              .filter((member) => member.is_active)
              .map((member) => {
                const teams = project.teams.length > 1 ? project.teams.filter((team) => team.member_ids.includes(member.id)).map((team) => team.name) : [];
                return (
                  <li key={member.id}>
                    <Avatar name={member.name} /> <span className="grow">{member.name}</span>
                    <span className="muted">{[...teams, ROLE_WORDS[member.role]].join(", ")}</span>
                  </li>
                );
              })}
          </ul>
        </section>
        <Links canEdit={canEdit} />
      </div>
    </div>
  );
}

function Progress() {
  const { project, items, stateOf } = useProject();
  const [report, setReport] = useState<StatusReportSummary | null>(null);
  // The page is still useful without the latest report.
  useEffect(() => void api<StatusReportSummary[]>("GET", `/projects/${project.id}/status-reports`).then(([latest]) => setReport(latest ?? null), () => {}), [project.id]);

  const category = (item: Item) => stateOf(item)?.category;
  const live = items.filter((item) => category(item) !== "cancelled");
  // Parents aren't counted themselves, so nothing counts twice.
  const parents = new Set(live.map((item) => item.parent_id));
  const pieces = live.filter((item) => !parents.has(item.id));
  const tally = (work: Item[]): Tally => {
    const done = work.filter((item) => category(item) === "done").length;
    const started = work.filter((item) => category(item) === "in_progress").length;
    return { done, started, waiting: work.length - done - started };
  };
  const byId = new Map(live.map((item) => [item.id, item]));
  const topOf = (item: Item): Item => {
    const parent = byId.get(item.parent_id ?? 0);
    return parent ? topOf(parent) : item;
  };
  const byTop = Map.groupBy(pieces, topOf);
  const epics = live.filter((item) => item.type === "epic" && item.parent_id === null);

  const all = tally(pieces);
  const isUnfinished = (item: Item) => category(item) !== "done";
  const overdue = pieces.filter((item) => isUnfinished(item) && item.due_date !== null && item.due_date < today()).length;
  const blocked = pieces.filter((item) => isUnfinished(item) && item.is_blocked).length;
  return (
    <section>
      <h2>Progress</h2>
      {report && (
        <p>
          <HealthBadge health={report.health} /> {report.summary.split("\n")[0]}{" "}
          <Link href={`/p/${project.key}/dashboard/status/${report.id}`}>Status report, {formatDate(report.day)}</Link>
        </p>
      )}
      {pieces.length === 0 ? (
        <p className="muted">There is no work yet.</p>
      ) : (
        <>
          <Bar tally={all} label="All work" />
          <dl className="totals">
            {(
              [
                ["Done", all.done],
                ["In progress", all.started],
                ["Not started", all.waiting],
                ["Overdue", overdue],
                ["Blocked", blocked],
              ] as const
            ).map(([name, number]) => (
              <div key={name}>
                <dt>{name}</dt>
                <dd>
                  <strong>{number}</strong>
                </dd>
              </div>
            ))}
          </dl>
        </>
      )}
      {epics.length > 0 && (
        <ul className="overview-epics" aria-label="Progress of each epic">
          {epics.map((epic) => {
            const inside = tally((byTop.get(epic) ?? []).filter((item) => item !== epic));
            const total = inside.done + inside.started + inside.waiting;
            return (
              <li key={epic.id}>
                <Link href={withItem(epic.key)}>
                  <ItemIcon item={epic} /> {epic.title}
                </Link>
                <span className="muted">{total > 0 ? `${inside.done} of ${total} done` : category(epic) === "done" ? "Done" : "Nothing inside it"}</span>
                {total > 0 && <Bar tally={inside} label={epic.title} />}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function KeyDates() {
  const { project, items, stateOf } = useProject();
  const progress = useProgress();
  const dated = items.filter((item) => stateOf(item)?.category !== "cancelled").flatMap((item) => [item.start_date, item.due_date].filter((date) => date !== null));
  const [first, last] = [dated.toSorted()[0], dated.toSorted().at(-1)];
  const dates: { key: string; date: string; name: ReactNode; note?: string; isLate?: boolean }[] = [
    ...(first ? [{ key: "first", date: first, name: "First planned work" }] : []),
    ...project.milestones.map((milestone) => ({
      key: `milestone ${milestone.id}`,
      date: milestone.date,
      name: milestone.name,
      note: milestone.is_reached ? "Reached" : progressWords(progress(milestone)),
      isLate: !milestone.is_reached && milestone.date < today(),
    })),
    ...project.sprints
      .filter((sprint) => sprint.status === "active" && sprint.end_date)
      .map((sprint) => ({ key: `sprint ${sprint.id}`, date: sprint.end_date!, name: `${sprintName(sprint, project)} ends`, isLate: sprint.end_date! < today() })),
    ...(last && last !== first ? [{ key: "last", date: last, name: "Last planned work" }] : []),
  ];
  return (
    <section>
      <h2>Key dates</h2>
      {dates.length === 0 && <p className="muted">Nothing has a date yet. Add milestones and dates on the timeline.</p>}
      <ul className="overview-dates">
        {dates
          .toSorted((a, b) => a.date.localeCompare(b.date))
          .map(({ key, date, name, note, isLate }) => (
            <li key={key}>
              <span className={isLate ? "overdue" : "muted"}>{formatDate(date)}</span>
              <span>
                {name}
                {note && <small className="muted"> {note}</small>}
              </span>
            </li>
          ))}
      </ul>
    </section>
  );
}

function Links({ canEdit }: { canEdit: boolean }) {
  const { project, attempt, refresh } = useProject();
  const [editing, setEditing] = useState<ProjectLink | "new" | null>(null);
  const link = editing === "new" ? null : editing;
  return (
    <section>
      <h2>Links</h2>
      {project.links.length === 0 && <p className="muted">Keep drawings, contracts and other systems within reach here.</p>}
      <ul className="settings-list">
        {project.links.map((one) => (
          <li key={one.id}>
            <a className="grow" href={one.address} target="_blank" rel="noreferrer">
              {one.title}
            </a>
            {canEdit && (
              <>
                <button className="quiet" aria-label={`Edit ${one.title}`} onClick={() => setEditing(one)}>
                  Edit
                </button>
                <ConfirmButton label="Delete" question={`Delete the link to ${one.title}?`} onConfirm={() => attempt(() => api("DELETE", `/project-links/${one.id}`))} />
              </>
            )}
          </li>
        ))}
      </ul>
      {canEdit && (
        <p>
          <button onClick={() => setEditing("new")}>Add a link</button>
        </p>
      )}
      {editing && (
        <Dialog title={link ? "Edit link" : "Add a link"} onClose={() => setEditing(null)}>
          <Form
            submit="Save link"
            onCancel={() => setEditing(null)}
            onSubmit={async (data) => {
              const body = { title: textFrom(data, "title"), address: textFrom(data, "address") };
              await (link ? api("PUT", `/project-links/${link.id}`, body) : api("POST", `/projects/${project.id}/links`, body));
              await refresh();
              setEditing(null);
            }}
          >
            <Field label="Address">
              <input name="address" required maxLength={2000} autoFocus placeholder="https://" defaultValue={link?.address} />
            </Field>
            <Field label="Name (optional)">
              <input name="title" maxLength={200} defaultValue={link?.title} />
            </Field>
          </Form>
        </Dialog>
      )}
    </section>
  );
}
