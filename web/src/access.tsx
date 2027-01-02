// On your account page: where you are signed in, and access tokens for your own scripts.

import { useCallback, useEffect, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { api, messageOf } from "./api";
import guide from "./api-guide.md?raw";
import { Link } from "./router";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, formatTime, textFrom } from "./ui";

interface SignIn {
  id: string;
  device: string;
  /** Both are empty for sign-ins from before we kept them. */
  started_at: string | null;
  used_at: string | null;
  is_this: boolean;
}

interface Token {
  id: number;
  name: string;
  is_read_only: boolean;
  created_at: string;
  used_at: string | null;
  last_day: string | null;
  is_over: boolean;
}

/** Loads a list, and loads it again after each change. */
function useList<T>(path: string) {
  const [list, setList] = useState<T[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const reload = useCallback(async () => setList(await api<T[]>("GET", path)), [path]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);
  async function change(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
      await reload();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }
  return { list, problem, reload, change };
}

export function SignIns() {
  const { list, problem, change } = useList<SignIn>("/me/sign-ins");
  return (
    <section>
      <h2>Where you're signed in</h2>
      <p className="muted">If you don't recognise one, sign it out and change your password.</p>
      <Problem message={problem} />
      <ul className="settings-list" aria-label="Where you're signed in">
        {list.map((one) => (
          <li key={one.id}>
            <span className="grow">
              {one.device || "Another device"}
              <br />
              <small className="muted">
                {[one.started_at && `Signed in ${formatTime(one.started_at)}`, !one.is_this && one.used_at && `last used around ${formatTime(one.used_at)}`].filter(Boolean).join(", ")}
              </small>
            </span>
            {one.is_this ? (
              <span className="tag">This one</span>
            ) : (
              <button aria-label={`Sign out ${one.device || "another device"}`} onClick={() => change(() => api("DELETE", `/me/sign-ins/${one.id}`))}>
                Sign out
              </button>
            )}
          </li>
        ))}
      </ul>
      {list.length > 1 && <ConfirmButton label="Sign out everywhere else" question="Sign out all of your other devices?" onConfirm={() => change(() => api("DELETE", "/me/sign-ins"))} />}
    </section>
  );
}

export function Tokens() {
  const { list, problem, reload, change } = useList<Token>("/me/tokens");
  const [isMaking, setMaking] = useState(false);
  const [made, setMade] = useState<string | null>(null);
  const [isCopied, setCopied] = useState(false);

  function close() {
    setMaking(false);
    setMade(null);
    setCopied(false);
  }

  return (
    <section>
      <h2>Access tokens</h2>
      <p className="muted">
        Let your own scripts read and change work as you. <Link href="/account/api">How to use them</Link>
      </p>
      <Problem message={problem} />
      <ul className="settings-list" aria-label="Access tokens">
        {list.map((token) => (
          <li key={token.id}>
            <span className="grow">
              {token.name}
              <br />
              <small className={token.is_over ? "overdue" : "muted"}>
                {token.is_over ? "Stopped working after" : token.last_day ? "Works until" : "Works until you delete it"}
                {token.last_day && ` ${formatDate(token.last_day)}`}
                {token.used_at ? `, last used around ${formatTime(token.used_at)}` : ", never used"}
              </small>
            </span>
            <span className="tag">{token.is_read_only ? "Only reads" : "Reads and changes"}</span>
            <ConfirmButton label="Delete" question={`Delete ${token.name}? Scripts that use it will stop working.`} onConfirm={() => change(() => api("DELETE", `/me/tokens/${token.id}`))} />
          </li>
        ))}
      </ul>
      <button onClick={() => setMaking(true)}>New access token</button>
      {isMaking && (
        <Dialog title={made ? "Your new access token" : "New access token"} onClose={close}>
          {made ? (
            <>
              <p>Copy it now, and keep it somewhere safe. It won't be shown again.</p>
              <Field label="Access token">
                <input className="code" readOnly value={made} onFocus={(event) => event.target.select()} autoFocus />
              </Field>
              <div className="buttons">
                {/* Browsers only allow copying on secure addresses. Elsewhere the text is selected, ready for Ctrl+C. */}
                {navigator.clipboard && <button onClick={() => void navigator.clipboard.writeText(made).then(() => setCopied(true), () => {})}>{isCopied ? "Copied" : "Copy"}</button>}
                <button className="primary" onClick={close}>
                  Done
                </button>
              </div>
            </>
          ) : (
            <Form
              submit="Make the token"
              onCancel={close}
              onSubmit={async (data) => {
                const { token } = await api<{ token: string }>("POST", "/me/tokens", {
                  name: textFrom(data, "name"),
                  can_write: textFrom(data, "may") === "write",
                  days: Number(data.get("days")) || null,
                  password: textFrom(data, "password"),
                });
                setMade(token);
                await reload();
              }}
            >
              <Field label="Name" hint="What it is for, such as Nightly report.">
                <input name="name" required maxLength={100} autoFocus />
              </Field>
              <Field label="What it can do">
                <select name="may">
                  <option value="read">Only read</option>
                  <option value="write">Read and change work</option>
                </select>
              </Field>
              <Field label="How long it works for">
                <select name="days" defaultValue="90">
                  <option value="30">30 days</option>
                  <option value="90">90 days</option>
                  <option value="365">A year</option>
                  <option value="">Until you delete it</option>
                </select>
              </Field>
              <Field label="Your password">
                <input name="password" type="password" required autoComplete="current-password" />
              </Field>
            </Form>
          )}
        </Dialog>
      )}
    </section>
  );
}

/** How to use the tokens. The examples show this server's own address. */
export function ApiGuide() {
  return (
    <div className="page narrow">
      <p>
        <Link href="/account">Back to your account</Link>
      </p>
      <div className="prose">
        <ReactMarkdown remarkPlugins={[remarkGfm]}>{guide.replaceAll("https://your-server", window.location.origin)}</ReactMarkdown>
      </div>
    </div>
  );
}
