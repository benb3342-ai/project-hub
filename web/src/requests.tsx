// What people outside the project have asked it for, and the form they ask with.

import { type FormEvent, useCallback, useEffect, useState } from "react";
import { type Question, type Request, type RequestForm, api, messageOf } from "./api";
import { assignableTo, startChanges, startsIn } from "./choices";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { StartSelect } from "./templates";
import { Dialog, Field, Form, Problem, count, formatDate, formatTime, textFrom } from "./ui";

export function Requests({ screen }: { screen: string }) {
  const { project, isAdmin } = useProject();
  const isForm = screen === "form" && isAdmin;
  return (
    <div className="page">
      {isAdmin && (
        <nav className="tabs sprint-screens" aria-label="Requests">
          <Link href={`/p/${project.key}/requests`} aria-current={isForm ? undefined : "page"}>
            Queue
          </Link>
          <Link href={`/p/${project.key}/requests/form`} aria-current={isForm ? "page" : undefined}>
            The form
          </Link>
        </nav>
      )}
      {isForm ? <SetUpForm /> : <Queue />}
    </div>
  );
}

function Queue() {
  const { project, attempt } = useProject();
  const [requests, setRequests] = useState<Request[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [deciding, setDeciding] = useState<{ request: Request; isAccepting: boolean } | null>(null);
  const reload = useCallback(async () => setRequests(await api("GET", `/projects/${project.id}/requests`)), [project.id]);
  // Look again when the number waiting changes, which the project page checks every so often.
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, project.requests_waiting]);

  if (!requests) return <Problem message={problem} />;
  const waiting = requests.filter((request) => request.status === "waiting");
  const decided = requests.filter((request) => request.status !== "waiting");
  const finish = async () => {
    setDeciding(null);
    await attempt(reload);
  };
  return (
    <>
      <h2>{waiting.length > 0 ? `${count(waiting.length, "request")} waiting` : "Nothing is waiting"}</h2>
      {waiting.length === 0 && <p className="muted">When someone sends the request form, what they ask for waits here until you accept or decline it.</p>}
      <ul className="requests">
        {waiting.map((request) => (
          <li key={request.id}>
            <h3>{request.title}</h3>
            <p className="muted">
              {request.name} ({request.contact}) asked on {formatTime(request.created_at)}.
              {request.needed_by && <strong> Needed by {formatDate(request.needed_by)}.</strong>}
            </p>
            {request.details && <p className="as-typed">{request.details}</p>}
            {request.answers.length > 0 && (
              <dl>
                {request.answers.map(({ question, answer }) => (
                  <div key={question}>
                    <dt>{question}</dt>
                    <dd>{answer}</dd>
                  </div>
                ))}
              </dl>
            )}
            <div className="buttons">
              <button className="primary" aria-label={`Accept ${request.title}`} onClick={() => setDeciding({ request, isAccepting: true })}>
                Accept
              </button>
              <button aria-label={`Decline ${request.title}`} onClick={() => setDeciding({ request, isAccepting: false })}>
                Decline
              </button>
            </div>
          </li>
        ))}
      </ul>
      {decided.length > 0 && (
        <section>
          <h2>Decided</h2>
          <ul className="settings-list">
            {decided.map((request) => (
              <li key={request.id}>
                <span className="grow">
                  {request.title}
                  <br />
                  <small className="muted">
                    {request.name} asked. {request.decided_by_name} {request.status} it
                    {request.reason && `, saying “${request.reason}”`}.
                  </small>
                </span>
                {request.item_key && <Link href={withItem(request.item_key)}>{request.item_key}</Link>}
                <span className="tag">{request.status === "accepted" ? "Accepted" : "Declined"}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {deciding && (deciding.isAccepting ? <Accept request={deciding.request} onDone={finish} onClose={() => setDeciding(null)} /> : <Decline request={deciding.request} onDone={finish} onClose={() => setDeciding(null)} />)}
    </>
  );
}

interface Deciding {
  request: Request;
  onDone: () => Promise<void>;
  onClose: () => void;
}

function Accept({ request, onDone, onClose }: Deciding) {
  const { project } = useProject();
  const starts = startsIn(project);
  const [start, setStart] = useState(starts.find((option) => option.key === "story")!);
  return (
    <Dialog title={`Accept “${request.title}”`} onClose={onClose}>
      <Form
        submit="Accept"
        onCancel={onClose}
        onSubmit={async (data) => {
          const assignee = Number(data.get("assignee"));
          await api("POST", `/requests/${request.id}/accept`, {
            ...startChanges(start),
            state_id: Number(data.get("state")),
            // Left out, a template can still choose someone.
            ...(assignee && { assignee_id: assignee }),
          });
          await onDone();
        }}
      >
        <p className="muted">This adds a work item with what they wrote. {request.name} can see when it is started and finished.</p>
        <Field label="Add it as">
          <StartSelect label="Add it as" starts={starts} value={start} onChoose={setStart} />
        </Field>
        <Field label="Column">
          <select name="state">
            {project.states.map((state) => (
              <option key={state.id} value={state.id}>
                {state.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Assign it to">
          <select name="assignee">
            <option value="">Nobody yet</option>
            {assignableTo(project).map((person) => (
              <option key={person.id} value={person.id}>
                {person.name}
              </option>
            ))}
          </select>
        </Field>
      </Form>
    </Dialog>
  );
}

function Decline({ request, onDone, onClose }: Deciding) {
  return (
    <Dialog title={`Decline “${request.title}”`} onClose={onClose}>
      <Form
        submit="Decline"
        onCancel={onClose}
        onSubmit={async (data) => {
          await api("POST", `/requests/${request.id}/decline`, { reason: textFrom(data, "reason") });
          await onDone();
        }}
      >
        <Field label="Why (optional)" hint={`${request.name} can read this on their request's page.`}>
          <textarea name="reason" rows={3} maxLength={2000} autoFocus />
        </Field>
      </Form>
    </Dialog>
  );
}

const NEW_FORM: RequestForm = { is_open: false, is_public: false, token: null, intro: "", questions: [] };

function SetUpForm() {
  const { project, refresh, attempt } = useProject();
  const [form, setForm] = useState<RequestForm | null>(null);
  const [questions, setQuestions] = useState<Question[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [isCopied, setCopied] = useState(false);
  const load = useCallback(async () => {
    const latest = (await api<RequestForm | null>("GET", `/projects/${project.id}/request-form`)) ?? NEW_FORM;
    setForm(latest);
    setQuestions(latest.questions);
  }, [project.id]);
  useEffect(() => void load().catch((cause) => setProblem(messageOf(cause))), [load]);
  if (!form) return <Problem message={problem} />;

  const address = `${window.location.origin}/ask/${form.token}`;
  const change = (index: number, changes: Partial<Question>) => setQuestions(questions.map((question, other) => (other === index ? { ...question, ...changes } : question)));
  return (
    <div className="narrow">
      <p className="muted">People who aren't in this project can ask it for work with a form. Each request waits in the queue until someone in the project accepts it.</p>
      {form.is_open && (
        <section className="notice">
          <Field label="Send people this address">
            <input readOnly value={address} onFocus={(event) => event.target.select()} />
          </Field>
          <div className="buttons">
            <button
              onClick={async () => {
                // Browsers only allow this on secure addresses. The box above still works for copying by hand.
                await navigator.clipboard?.writeText(address);
                setCopied(Boolean(navigator.clipboard));
              }}
            >
              {isCopied ? "Copied" : "Copy"}
            </button>
            <a href={address} target="_blank" rel="noreferrer">
              See the form
            </a>
            <button
              className="quiet"
              onClick={() => attempt(async () => {
                await api("POST", `/projects/${project.id}/request-form/address`);
                setCopied(false);
                await load();
              })}
            >
              Change the address, so this one stops working
            </button>
          </div>
        </section>
      )}
      <Form
        submit="Save"
        onSubmit={async (data) => {
          const who = textFrom(data, "who");
          const body = { is_open: who !== "nobody", is_public: who === "anyone", intro: textFrom(data, "intro"), questions: questions.filter((question) => question.text.trim()) };
          await api("PUT", `/projects/${project.id}/request-form`, body);
          await Promise.all([load(), refresh()]);
        }}
      >
        <Field label="Who can use the form" hint="“Anyone” includes people without an account, if they can reach this server and know the address.">
          <select name="who" key={String([form.is_open, form.is_public])} defaultValue={!form.is_open ? "nobody" : form.is_public ? "anyone" : "accounts"}>
            <option value="nobody">Nobody: the form is closed</option>
            <option value="accounts">Anyone with a Project Hub account</option>
            <option value="anyone">Anyone with the address</option>
          </select>
        </Field>
        <Field label="Introduction (optional)" hint="Shown at the top, such as what you can help with and how long it takes.">
          <textarea name="intro" rows={4} maxLength={20000} defaultValue={form.intro} />
        </Field>
        <fieldset>
          <legend>Your own questions</legend>
          <p className="muted">The form always asks what they need, for any details, and when they need it by.</p>
          {questions.map((question, index) => (
            <div key={index} className="pair question">
              <input
                className="grow"
                aria-label={`Question ${index + 1}`}
                maxLength={300}
                value={question.text}
                onChange={(event: FormEvent<HTMLInputElement>) => change(index, { text: event.currentTarget.value })}
              />
              <label>
                <input type="checkbox" checked={question.is_needed} onChange={(event) => change(index, { is_needed: event.target.checked })} /> Must be answered
              </label>
              <button type="button" className="quiet" aria-label={`Remove question ${index + 1}`} onClick={() => setQuestions(questions.filter((_, other) => other !== index))}>
                ✕
              </button>
            </div>
          ))}
          {questions.length < 20 && (
            <button type="button" onClick={() => setQuestions([...questions, { text: "", is_needed: false }])}>
              Add a question
            </button>
          )}
        </fieldset>
      </Form>
    </div>
  );
}
