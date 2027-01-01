// Asking a project for work: the form that people outside it fill in, and the page that says how their request is going.
// They are outside the rest of the app, because they can work without signing in.

import { type ReactNode, useCallback, useEffect, useState } from "react";
import { ApiError, type Progress, type Question, api, messageOf } from "./api";
import { Link, navigate } from "./router";
import { SignIn } from "./sign-in";
import { Field, Form, Problem, formatDate, formatTime, localDay, textFrom } from "./ui";

interface OpenForm {
  project_name: string;
  intro: string;
  questions: Question[];
  /** Null for someone who hasn't signed in. */
  your_name: string | null;
  yours: Progress[];
}

function Page({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="ask">
      <p className="brand">
        <img src="/icon.svg" alt="" /> Project Hub
      </p>
      <h1>{title}</h1>
      {children}
    </main>
  );
}

/** Says how a request is going, in the words of whoever asked. */
function standing({ status, category, state_name }: Progress): string {
  if (status === "waiting") return "Waiting for someone to look at it";
  if (status === "declined") return "Declined";
  if (category === "done") return "Done";
  if (category === "cancelled") return "Cancelled";
  return category === "in_progress" ? "Being worked on" : state_name ? "Accepted, and waiting to start" : "Accepted";
}

export function AskForm({ token }: { token: string }) {
  const [form, setForm] = useState<OpenForm | null>(null);
  const [needsAccount, setNeedsAccount] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setForm(await api("GET", `/ask/${encodeURIComponent(token)}`));
      setNeedsAccount(false);
    } catch (cause) {
      const status = cause instanceof ApiError ? cause.status : 0;
      if (status === 401) setNeedsAccount(true);
      else setProblem(status === 404 ? "This form is closed, or its address has changed. Ask whoever sent you here for a new one." : messageOf(cause));
    }
  }, [token]);
  useEffect(() => void load(), [load]);

  if (needsAccount) return <SignIn onSignedIn={load} />;
  if (!form) return problem ? <Page title="Ask for work"><Problem message={problem} /></Page> : null;
  return (
    <Page title={`Ask ${form.project_name} for work`}>
      {form.intro && <p className="as-typed">{form.intro}</p>}
      <Form
        submit="Send request"
        onSubmit={async (data) => {
          const sent = await api<{ token: string }>("POST", `/ask/${encodeURIComponent(token)}`, {
            title: textFrom(data, "title"),
            details: textFrom(data, "details"),
            needed_by: textFrom(data, "needed_by") || null,
            name: textFrom(data, "name"),
            contact: textFrom(data, "contact"),
            answers: form.questions.map((_, index) => textFrom(data, `answer ${index}`)),
          });
          navigate(`/asked/${sent.token}`);
        }}
      >
        {form.your_name === null && (
          <div className="ask-who">
            <Field label="Your name">
              <input name="name" required maxLength={100} autoComplete="name" />
            </Field>
            <Field label="How to reach you" hint="An email address or a phone number.">
              <input name="contact" required maxLength={200} />
            </Field>
          </div>
        )}
        <Field label="What do you need?" hint="A few words that sum it up.">
          <input name="title" required maxLength={300} />
        </Field>
        <Field label="Details (optional)">
          <textarea name="details" rows={6} maxLength={20000} />
        </Field>
        {form.questions.map((question, index) => (
          <Field key={index} label={question.is_needed ? question.text : `${question.text} (optional)`}>
            <textarea name={`answer ${index}`} rows={2} maxLength={20000} required={question.is_needed} />
          </Field>
        ))}
        <Field label="Needed by (optional)">
          <input name="needed_by" type="date" />
        </Field>
      </Form>
      {form.your_name !== null && <p className="muted">It will be sent as {form.your_name}.</p>}
      {form.yours.length > 0 && (
        <section>
          <h2>What you have asked for</h2>
          <ul className="rows">
            {form.yours.map((request) => (
              <li key={request.token}>
                <Link className="row" href={`/asked/${request.token}`}>
                  <span className="title">{request.title}</span>
                  <span className="muted">{formatDate(localDay(new Date(request.created_at)))}</span>
                  <span className="tag">{standing(request)}</span>
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}
    </Page>
  );
}

export function Asked({ token }: { token: string }) {
  const [request, setRequest] = useState<Progress | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    api<Progress>("GET", `/asked/${encodeURIComponent(token)}`).then(setRequest, (cause) => setProblem(messageOf(cause)));
  }, [token]);
  if (!request) return problem ? <Page title="Your request"><Problem message={problem} /></Page> : null;
  return (
    <Page title={request.title}>
      <p className="standing">{standing(request)}</p>
      {request.reason && <blockquote>{request.reason}</blockquote>}
      <p className="muted">
        Sent to {request.project_name} on {formatTime(request.created_at)}.
      </p>
      {request.status !== "declined" && request.category !== "done" && <p>Keep this page's address, such as in your bookmarks. Come back to it to see how your request is going.</p>}
    </Page>
  );
}
