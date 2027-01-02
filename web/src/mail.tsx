// Emails: setting up the mail server on the Admin page, and choosing what to get on your own page.

import { useCallback, useEffect, useState } from "react";
import { type Account, api, messageOf } from "./api";
import { Field, Form, Problem, textFrom } from "./ui";

interface Mail {
  is_on: boolean;
  host: string;
  port: number;
  security: string;
  certificate: string;
  username: string;
  is_password_set: boolean;
  sender: string;
  site: string;
  /** What went wrong the last time, if anything did. */
  problem: string | null;
}

export function MailSettings({ account }: { account: Account }) {
  const [settings, setSettings] = useState<Mail | null>(null);
  const [isOn, setIsOn] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    const latest = await api<Mail>("GET", "/admin/mail");
    setSettings(latest);
    setIsOn(latest.is_on);
  }, []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  async function save(data: FormData) {
    setNotice(null);
    setProblem(null);
    const password = textFrom(data, "mail_password");
    // The boxes aren't there while this is turned off, so keep what was in them.
    const text = (name: "host" | "security" | "certificate" | "username" | "sender" | "site") => (isOn ? textFrom(data, name) : settings![name]);
    await api("PUT", "/admin/mail", {
      is_on: isOn,
      host: text("host"),
      port: isOn ? Number(data.get("port")) : settings!.port,
      security: text("security"),
      certificate: text("certificate"),
      username: text("username"),
      sender: text("sender"),
      site: text("site"),
      password,
      keep_password: password === "",
    });
    await reload();
    setNotice(isOn ? "Saved. Send yourself a test to check that it works." : "Saved.");
  }

  async function sendTest() {
    setBusy(true);
    setNotice(null);
    setProblem(null);
    try {
      await api("POST", "/admin/mail/test");
      setNotice(`Sent to ${account.email}. Check that it arrives.`);
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    setBusy(false);
  }

  return (
    <section>
      <h2>Email</h2>
      <p className="muted">
        Sends people what is new in their inbox, through your own mail server. Each person chooses what they get. What they have already read
        isn't sent.
      </p>
      {settings?.problem && !problem && <Problem message={`Emails aren't being sent: ${settings.problem}`} />}
      {settings && (
        <Form key={String(settings.is_password_set)} submit="Save email settings" onSubmit={save}>
          <label className="check">
            <input type="checkbox" checked={isOn} onChange={(event) => setIsOn(event.target.checked)} /> Send emails
          </label>
          {isOn && (
            <>
              <div className="pair">
                <Field label="Mail server">
                  <input name="host" required placeholder="mail.example.com" defaultValue={settings.host} spellCheck={false} />
                </Field>
                <Field label="Port">
                  <input name="port" type="number" required min={1} max={65535} defaultValue={settings.port || 587} />
                </Field>
              </div>
              <Field label="Connection">
                <select name="security" defaultValue={settings.security || "starttls"}>
                  <option value="starttls">Private once connected (STARTTLS, usually port 587)</option>
                  <option value="tls">Private from the start (TLS, usually port 465)</option>
                  <option value="none">Not private (usually port 25)</option>
                </select>
              </Field>
              <div className="pair">
                <Field label="Username (optional)">
                  <input name="username" defaultValue={settings.username} autoComplete="off" spellCheck={false} />
                </Field>
                <Field label="Password (optional)" hint={settings.is_password_set ? "Leave it empty to keep the one you gave." : undefined}>
                  <input name="mail_password" type="password" autoComplete="new-password" />
                </Field>
              </div>
              <div className="pair">
                <Field label="Send from" hint="Nobody at Project Hub reads replies, so an address that nobody uses is fine.">
                  <input name="sender" type="email" required placeholder="project-hub@example.com" defaultValue={settings.sender} />
                </Field>
                <Field label="Address of Project Hub" hint="For the links in emails. It must work from people's own computers.">
                  <input name="site" type="url" required defaultValue={settings.site || window.location.origin} />
                </Field>
              </div>
              <Field
                label="Mail server's certificate authority (optional)"
                hint="Only needed if your organisation issues its own certificates. Paste the text that starts -----BEGIN CERTIFICATE-----."
              >
                <textarea name="certificate" rows={3} className="code" defaultValue={settings.certificate} />
              </Field>
            </>
          )}
        </Form>
      )}
      <Problem message={problem} />
      {notice && (
        <p className="notice spaced" role="status">
          {notice}
        </p>
      )}
      {settings?.is_on && (
        <button onClick={sendTest} disabled={busy}>
          {busy ? "Sending…" : "Send yourself a test"}
        </button>
      )}
    </section>
  );
}

/** What someone gets by email, on their own page. */
export function EmailChoice({ account, onChanged }: { account: Account; onChanged: () => Promise<void> }) {
  const [problem, setProblem] = useState<string | null>(null);
  async function choose(email_news: string) {
    setProblem(null);
    try {
      await api("PUT", "/me/email", { email_news });
      await onChanged();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
  }
  return (
    <section>
      <h2>Emails</h2>
      <Field label={`What to send to ${account.email}`} hint="News waits five minutes, so that several changes come together. What you have read isn't sent.">
        <select value={account.email_news} onChange={(event) => void choose(event.target.value)}>
          <option value="mine">Only what is for me: work given to me, mentions and due dates</option>
          <option value="all">Everything in my inbox</option>
          <option value="none">Nothing</option>
        </select>
      </Field>
      <Problem message={problem} />
    </section>
  );
}
