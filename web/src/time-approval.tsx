// Approving time: what a person sees about their own week, and the weeks that wait for whoever approves them.

import { useCallback, useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { addDays } from "./days";
import { Link } from "./router";
import { TypeIcon, type TypeLook } from "./type-icons";
import { Dialog, Field, Form, Problem, addressOf, count, formatDate, formatShortDate, textFrom } from "./ui";

/** What a timesheet says about approval. */
export interface Approval {
  /** Empty if nobody has to approve this person's time. */
  approver_name: string | null;
  /** Empty until it is sent. */
  status: "waiting" | "approved" | "returned" | null;
  reason: string | null;
  decided_by_name: string | null;
}

interface SentWeek {
  user_id: number;
  name: string;
  monday: string;
  status: "waiting" | "approved" | "returned";
  reason: string;
  decided_at: string | null;
  decided_by_name: string | null;
  /** Whether it waits for this person, rather than for someone else that an administrator could step in for. */
  is_mine: boolean;
  hours: number;
}

/** Work that the approver can't open has no key or title. */
interface Entry extends TypeLook {
  item_id: number;
  day: string;
  hours: number;
  overtime: number;
  notes: string | null;
  key: string | null;
  title: string | null;
}

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });
const WEEKDAY = new Intl.DateTimeFormat("en-GB", { weekday: "short", timeZone: "UTC" });
const CHANGED = "approvals-changed";

/** How many weeks wait for this person to approve them. */
export function useWaitingWeeks(): number {
  const [waiting, setWaiting] = useState(0);
  useEffect(() => {
    const refresh = () => {
      if (!document.hidden) void api<{ waiting: number }>("GET", "/sent-weeks/count").then((found) => setWaiting(found.waiting), () => {});
    };
    refresh();
    const timer = setInterval(refresh, 60_000);
    window.addEventListener(CHANGED, refresh);
    return () => {
      clearInterval(timer);
      window.removeEventListener(CHANGED, refresh);
    };
  }, []);
  return waiting;
}

/** Above the person's own timesheet: whether the week has been approved, and the button that sends it. */
export function WeekApproval({ monday, approval, hours, onChanged }: { monday: string; approval: Approval; hours: number; onChanged: () => Promise<void> }) {
  const [problem, setProblem] = useState<string | null>(null);
  const { status, approver_name, decided_by_name } = approval;
  if (!approver_name && !status) return null;
  async function attempt(method: "PUT" | "DELETE") {
    setProblem(null);
    await api(method, `/timesheet/${monday}/send`).catch((cause) => setProblem(messageOf(cause)));
    await onChanged();
  }
  return (
    <>
      <div className="notice" role="status">
        {status === "approved" && <span>{decided_by_name} approved this week, so its time can't change.</span>}
        {status === "waiting" && <span>This week is waiting for {approver_name ?? "someone"} to approve it. Its time can't change until then.</span>}
        {status === "returned" && (
          <span>
            {decided_by_name} sent this week back: {approval.reason}
          </span>
        )}
        {!status && <span>{approver_name} approves your time. Send the week when it is complete.</span>}
        {status === "waiting" && <button onClick={() => attempt("DELETE")}>Take it back</button>}
        {(!status || status === "returned") && approver_name && (
          <button className="primary" disabled={hours === 0} onClick={() => attempt("PUT")}>
            {status ? "Send it again" : "Send for approval"}
          </button>
        )}
      </div>
      <Problem message={problem} />
    </>
  );
}

export function TimeApprovals() {
  const [weeks, setWeeks] = useState<SentWeek[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<SentWeek | null>(null);
  const reload = useCallback(async () => setWeeks(await api("GET", "/sent-weeks")), []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);
  if (!weeks) return <Problem message={problem} />;

  const waiting = weeks.filter((week) => week.status === "waiting");
  const decided = weeks.filter((week) => week.status !== "waiting");
  const row = (week: SentWeek) => (
    <li key={`${week.user_id} ${week.monday}`}>
      <button className="row quiet" onClick={() => setOpen(week)}>
        <span className="title">
          {week.name}, {weekName(week.monday)}
        </span>
        <span className="muted">{count(week.hours, "hour")}</span>
        {week.status !== "waiting" && (
          <span className="tag">
            {week.status === "approved" ? "Approved" : "Sent back"} by {week.decided_by_name}
          </span>
        )}
        {week.status === "waiting" && !week.is_mine && <span className="tag">For someone else to approve</span>}
      </button>
    </li>
  );
  return (
    <>
      <h2>Waiting for approval</h2>
      {waiting.length === 0 ? <p className="muted">Nothing is waiting.</p> : <ul className="rows approvals" aria-label="Waiting for approval">{waiting.map(row)}</ul>}
      {decided.length > 0 && (
        <>
          <h2>Dealt with</h2>
          <ul className="rows approvals" aria-label="Dealt with">
            {decided.map(row)}
          </ul>
        </>
      )}
      <p className="muted explanation">
        People whose time you approve send you each week when it is complete. Nobody can change its time after that, unless you send it back. An administrator
        chooses who approves whose time, in Admin.
      </p>
      {open && (
        <WeekDialog
          week={open}
          onClose={() => setOpen(null)}
          onDecided={async () => {
            await reload();
            window.dispatchEvent(new Event(CHANGED));
            setOpen(null);
          }}
        />
      )}
    </>
  );
}

const weekName = (monday: string) => `${formatShortDate(monday)} to ${formatDate(addDays(monday, 6))}`;

function WeekDialog({ week, onClose, onDecided }: { week: SentWeek; onClose: () => void; onDecided: () => Promise<void> }) {
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isReturning, setReturning] = useState(false);
  const path = `/sent-weeks/${week.user_id}/${week.monday}`;
  useEffect(() => void api<{ entries: Entry[] }>("GET", path).then((found) => setEntries(found.entries), (cause) => setProblem(messageOf(cause))), [path]);

  const days = Array.from({ length: 7 }, (_, index) => addDays(week.monday, index));
  const sum = (list: Entry[]) => number.format(list.reduce((total, entry) => total + entry.hours, 0));
  const overtime = entries?.reduce((total, entry) => total + entry.overtime, 0) ?? 0;
  const notes = entries?.filter((entry) => entry.notes) ?? [];
  return (
    <Dialog title={`${week.name}, ${weekName(week.monday)}`} className="wide-dialog" onClose={onClose}>
      <Problem message={problem} />
      {entries && (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>Work</th>
                {days.map((day) => (
                  <th key={day} className="number">
                    {WEEKDAY.format(new Date(day))}
                  </th>
                ))}
                <th className="number">Total</th>
              </tr>
            </thead>
            <tbody>
              {[...Map.groupBy(entries, (entry) => entry.item_id)].map(([id, own]) => (
                <tr key={id}>
                  <td className="task">
                    {own[0]!.key ? (
                      <>
                        <TypeIcon {...own[0]!} /> <Link href={addressOf(own[0]!.key)}>{own[0]!.key}</Link> {own[0]!.title}
                      </>
                    ) : (
                      <span className="muted">Work that you can't open</span>
                    )}
                  </td>
                  {days.map((day) => (
                    <td key={day} className="number">
                      {own.some((entry) => entry.day === day) && sum(own.filter((entry) => entry.day === day))}
                    </td>
                  ))}
                  <td className="number">{sum(own)}</td>
                </tr>
              ))}
            </tbody>
            <tfoot>
              <tr className="sum">
                <th scope="row">Total</th>
                {days.map((day) => (
                  <td key={day} className="number">
                    {sum(entries.filter((entry) => entry.day === day))}
                  </td>
                ))}
                <td className="number">{sum(entries)}</td>
              </tr>
            </tfoot>
          </table>
        </div>
      )}
      {overtime > 0 && <p>{count(overtime, "hour")} of this is overtime.</p>}
      {notes.length > 0 && (
        <ul className="muted">
          {notes.map((entry) => (
            <li key={`${entry.item_id} ${entry.day}`}>
              {entry.key ?? "Other work"}, {formatShortDate(entry.day)}: {entry.notes}
            </li>
          ))}
        </ul>
      )}
      {week.status === "returned" && <p>Sent back because: {week.reason}</p>}
      {isReturning ? (
        <Form
          submit="Send back"
          onCancel={() => setReturning(false)}
          onSubmit={async (data) => {
            await api("POST", path, { is_approved: false, reason: textFrom(data, "reason") });
            await onDecided();
          }}
        >
          <Field label="What needs to change">
            <input name="reason" required maxLength={500} autoFocus />
          </Field>
        </Form>
      ) : (
        <div className="buttons">
          {week.status === "waiting" && (
            <button
              className="primary"
              onClick={() =>
                api("POST", path, { is_approved: true })
                  .then(onDecided)
                  .catch((cause) => setProblem(messageOf(cause)))
              }
            >
              Approve
            </button>
          )}
          {week.status !== "returned" && <button onClick={() => setReturning(true)}>Send back</button>}
          <button onClick={onClose}>Close</button>
        </div>
      )}
    </Dialog>
  );
}
