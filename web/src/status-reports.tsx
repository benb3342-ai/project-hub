// Status reports: one page that a manager can read, print or save as a PDF.

import { useCallback, useEffect, useState } from "react";
import { type Health, type ReportedWork, type StatusReport, type StatusReportSummary, api, messageOf } from "./api";
import { slipWords } from "./baselines";
import { useProject } from "./project";
import { Link, navigate } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, count, formatDate, textFrom, today } from "./ui";

const HEALTHS: Record<Health, string> = { on_track: "On track", at_risk: "At risk", off_track: "Off track" };
const PERIODS = [7, 14, 30];

export function HealthBadge({ health }: { health: Health }) {
  return <span className={`health ${health}`}>{HEALTHS[health]}</span>;
}

/** Every report so far, and a button to write another. */
export function StatusReports() {
  const { project, canEdit } = useProject();
  const [reports, setReports] = useState<StatusReportSummary[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isWriting, setWriting] = useState(false);
  const list = `/projects/${project.id}/status-reports`;
  useEffect(() => void api<StatusReportSummary[]>("GET", list).then(setReports, (cause) => setProblem(messageOf(cause))), [list]);
  if (!reports) return <Problem message={problem} />;

  return (
    <>
      <div className="toolbar">
        <span className="muted">One page on how the project is going, to share with people who don't use Project Hub every day.</span>
        <span className="space" />
        {canEdit && (
          <button className="primary" onClick={() => setWriting(true)}>
            Write a report
          </button>
        )}
      </div>
      {reports.length === 0 && <p className="muted">There are no reports yet.</p>}
      <ul className="rows" aria-label="Status reports">
        {reports.map((report) => (
          <li key={report.id}>
            <Link className="row" href={`/p/${project.key}/dashboard/status/${report.id}`}>
              <strong>{formatDate(report.day)}</strong>
              <HealthBadge health={report.health} />
              <span className="title">{report.summary.split("\n")[0]}</span>
              <span className="muted">{report.created_by_name}</span>
            </Link>
          </li>
        ))}
      </ul>
      {isWriting && (
        <ReportForm
          onClose={() => setWriting(false)}
          onSave={async (words, period) => {
            const { id } = await api<{ id: number }>("POST", list, { ...words, period, day: today() });
            navigate(`/p/${project.key}/dashboard/status/${id}`);
          }}
        />
      )}
    </>
  );
}

type Words = Pick<StatusReport, "health" | "summary" | "risks">;

/** Writes a new report, or changes the words in one. */
function ReportForm({ report, onClose, onSave }: { report?: StatusReport; onClose: () => void; onSave: (words: Words, period: number) => Promise<void> }) {
  return (
    <Dialog title={report ? "Edit report" : "Write a report"} className="details-dialog" onClose={onClose}>
      <Form
        submit={report ? "Save" : "Create report"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const words = { health: textFrom(data, "health") as Health, summary: textFrom(data, "summary"), risks: textFrom(data, "risks") };
          await onSave(words, Number(data.get("period")));
        }}
      >
        <div className="pair">
          <Field label="How is it going?">
            <select name="health" defaultValue={report?.health ?? "on_track"}>
              {Object.entries(HEALTHS).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          {!report && (
            <Field label="Period">
              <select name="period" defaultValue={7}>
                {PERIODS.map((days) => (
                  <option key={days} value={days}>
                    Last {days} days
                  </option>
                ))}
              </select>
            </Field>
          )}
        </div>
        <Field label="Summary (optional)" hint="What a busy reader should know, in a few sentences.">
          <textarea name="summary" rows={4} maxLength={5000} defaultValue={report?.summary} autoFocus />
        </Field>
        <Field label="Risks and help needed (optional)">
          <textarea name="risks" rows={4} maxLength={5000} defaultValue={report?.risks} />
        </Field>
        <p className="muted">
          {report
            ? "The figures stay as they were when the report was written."
            : "Progress, dates, late work and recent changes are added for you, as they are now. Costs are never included."}
        </p>
      </Form>
    </Dialog>
  );
}

export function ReportDocument({ id }: { id: number }) {
  const { project, account, canEdit, isAdmin } = useProject();
  const [report, setReport] = useState<StatusReport | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isEditing, setEditing] = useState(false);
  const reload = useCallback(() => api<StatusReport>("GET", `/status-reports/${id}`).then(setReport), [id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  // Browsers suggest the page's title as the name of the PDF.
  const title = report && `${project.name} status ${report.day}`;
  useEffect(() => {
    if (!title) return;
    const before = document.title;
    document.title = title;
    return () => void (document.title = before);
  }, [title]);

  const everyReport = `/p/${project.key}/dashboard/status`;
  if (!report) return <Problem message={problem} />;
  const { progress, finished, overdue, held_up, coming, moved, milestones, plan } = report.figures;
  const percent = progress.total === 0 ? 0 : Math.floor((progress.done / progress.total) * 100);
  const days = count(report.period, "day");

  return (
    <>
      <div className="document-choices">
        <p>
          <Link href={everyReport}>All status reports</Link>
        </p>
        <div className="buttons">
          <button className="primary" onClick={() => window.print()}>
            Print or save as PDF
          </button>
          {canEdit && (isAdmin || report.created_by === account.id) && (
            <>
              <button onClick={() => setEditing(true)}>Edit</button>
              <ConfirmButton
                label="Delete report"
                question={`Delete the report of ${formatDate(report.day)}? This can't be undone.`}
                onConfirm={async () => {
                  await api("DELETE", `/status-reports/${id}`);
                  navigate(everyReport);
                }}
              />
            </>
          )}
          <span className="muted">To get a PDF, choose “Save as PDF” as the printer.</span>
        </div>
      </div>

      <article className="document status-report" aria-label="Status report">
        <header>
          <div className="muted">Status report, {formatDate(report.day)}</div>
          <h1>
            {project.name} <HealthBadge health={report.health} />
          </h1>
          <div className="muted">Written by {report.created_by_name}</div>
        </header>
        {report.summary && <p className="plain-text">{report.summary}</p>}

        <dl className="figures">
          <div>
            <dt>Done</dt>
            <dd>
              {percent}%{" "}
              <div className="muted">
                {progress.done} of {count(progress.total, "work item")}
              </div>
            </dd>
          </div>
          <div>
            <dt>Last {days}</dt>
            <dd>
              {finished.count} finished <div className="muted">{progress.added} added</div>
            </dd>
          </div>
          <div>
            <dt>Under way</dt>
            <dd>{progress.in_progress}</dd>
          </div>
          {plan.end && (
            <div>
              <dt>Plan ends</dt>
              <dd>
                {formatDate(plan.end)}
                {plan.baseline && plan.baseline.slip !== null && (
                  <div className={plan.baseline.slip > 0 ? "overdue" : "muted"}>
                    {slipWords(plan.baseline.slip)}
                    {plan.baseline.slip !== 0 && ` than ${plan.baseline.name}`}
                  </div>
                )}
              </dd>
            </div>
          )}
        </dl>
        {progress.total > 0 && <progress max={progress.total} value={progress.done} aria-label="Work done" />}

        {report.risks && (
          <section>
            <h2>Risks and help needed</h2>
            <p className="plain-text">{report.risks}</p>
          </section>
        )}
        {milestones.length > 0 && (
          <section>
            <h2>Milestones</h2>
            <table className="lines">
              <tbody>
                {milestones.map((milestone, index) => (
                  <tr key={index}>
                    <td className="task">{milestone.name}</td>
                    <td>{formatDate(milestone.date)}</td>
                    <td>
                      {milestone.is_reached ? "Reached" : milestone.date < report.day ? <span className="overdue">Missed</span> : "Coming up"}
                      {milestone.total > 0 && !milestone.is_reached && `, ${milestone.done} of ${milestone.total} done`}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        <Work title="Overdue" work={overdue} />
        <Work title="Waiting for other work" work={held_up} />
        {moved.count > 0 && (
          <section>
            <h2>
              Dates changed in the last {days} ({moved.count})
            </h2>
            <table className="lines">
              <tbody>
                {moved.items.map((item) => (
                  <tr key={item.key}>
                    <td className="task">
                      {item.key} {item.title}
                    </td>
                    <td>
                      {formatDate(item.before)}
                    </td>
                    <td>now {formatDate(item.now)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <More all={moved.count} listed={moved.items.length} />
          </section>
        )}
        <Work title={`Finished in the last ${days}`} work={finished} isFinished />
        <Work title={`Due in the next ${days}`} work={coming} />
      </article>
      {isEditing && (
        <ReportForm
          report={report}
          onClose={() => setEditing(false)}
          onSave={async (words) => {
            await api("PATCH", `/status-reports/${id}`, words);
            await reload();
            setEditing(false);
          }}
        />
      )}
    </>
  );
}

const More = ({ all, listed }: { all: number; listed: number }) => (all > listed ? <p className="muted">And {all - listed} more.</p> : null);

function Work({ title, work, isFinished }: { title: string; work: ReportedWork; isFinished?: boolean }) {
  if (work.count === 0) return null;
  return (
    <section>
      <h2>
        {title} ({work.count})
      </h2>
      <table className="lines">
        <tbody>
          {work.items.map((item) => (
            <tr key={item.key}>
              <td className="task">
                {item.key} {item.title}
              </td>
              <td>{item.assignee ?? "Unassigned"}</td>
              <td>{item.due_date && !isFinished && `Due ${formatDate(item.due_date)}`}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <More all={work.count} listed={work.items.length} />
    </section>
  );
}
