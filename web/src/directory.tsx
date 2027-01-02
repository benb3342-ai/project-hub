// Signing in with company accounts, on the Admin page.

import { useCallback, useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { Field, Form, Problem, count, textFrom } from "./ui";

interface Directory {
  is_on: boolean;
  address: string;
  certificate: string;
  is_insecure: boolean;
  reader: string;
  is_password_set: boolean;
  base: string;
  group: string;
  adds_people: boolean;
}

export function CompanyAccounts({ onChanged }: { onChanged: () => Promise<void> }) {
  const [settings, setSettings] = useState<Directory | null>(null);
  const [isOn, setIsOn] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const reload = useCallback(async () => {
    const latest = await api<Directory>("GET", "/admin/directory");
    setSettings(latest);
    setIsOn(latest.is_on);
  }, []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  async function save(data: FormData) {
    setNotice(null);
    const password = textFrom(data, "reader_password");
    // The boxes aren't there while this is turned off, so keep what was in them.
    const text = (name: "address" | "certificate" | "reader" | "base" | "group") => (isOn ? textFrom(data, name) : settings![name]);
    const answer = await api<{ found: number | null }>("PUT", "/admin/directory", {
      is_on: isOn,
      address: text("address"),
      certificate: text("certificate"),
      reader: text("reader"),
      base: text("base"),
      group: text("group"),
      is_insecure: isOn ? data.has("is_insecure") : settings!.is_insecure,
      adds_people: isOn ? data.has("adds_people") : settings!.adds_people,
      reader_password: password,
      keep_password: password === "",
    });
    await Promise.all([reload(), onChanged()]);
    setNotice(answer.found == null ? "Saved." : `Saved. It works, and found ${count(answer.found, "account")} who could sign in.`);
  }

  return (
    <section>
      <h2>Company accounts</h2>
      <p className="muted">
        Lets people sign in with the same username and password as their work computer, from Active Directory or another LDAP directory. Project
        Hub never keeps their password. Anyone who leaves the directory is locked out within an hour.
      </p>
      <Problem message={problem} />
      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}
      {settings && (
        <Form key={String(settings.is_password_set)} submit="Save company accounts" onSubmit={save}>
          <label className="check">
            <input type="checkbox" checked={isOn} onChange={(event) => setIsOn(event.target.checked)} /> Let people sign in with their company
            account
          </label>
          {isOn && (
            <>
              <Field label="Address of the directory" hint="ldaps:// is private from the start. ldap:// becomes private once connected.">
                <input name="address" required placeholder="ldaps://dc1.example.com" defaultValue={settings.address} spellCheck={false} />
              </Field>
              <Field label="Where people are in it">
                <input name="base" required placeholder="OU=Staff,DC=example,DC=com" defaultValue={settings.base} spellCheck={false} />
              </Field>
              <div className="pair">
                <Field label="Account to look people up with" hint="One that can only read is best. Leave it empty if anyone may look.">
                  <input name="reader" defaultValue={settings.reader} autoComplete="off" spellCheck={false} />
                </Field>
                <Field label="Its password" hint={settings.is_password_set ? "Leave it empty to keep the one you gave." : undefined}>
                  <input name="reader_password" type="password" autoComplete="new-password" />
                </Field>
              </div>
              <Field label="Only people in this group (optional)" hint="The whole name of the group. People in groups inside it don't count.">
                <input name="group" placeholder="CN=Project Hub,OU=Groups,DC=example,DC=com" defaultValue={settings.group} spellCheck={false} />
              </Field>
              <Field
                label="Certificate authority (optional)"
                hint="Only needed if your organisation issues its own certificates. Paste the text that starts -----BEGIN CERTIFICATE-----."
              >
                <textarea name="certificate" rows={3} className="code" defaultValue={settings.certificate} />
              </Field>
              <label className="check">
                <input name="adds_people" type="checkbox" defaultChecked={settings.adds_people} /> Give people an account here the first time they
                sign in. They see no projects until someone adds them to one.
              </label>
              <label className="check">
                <input name="is_insecure" type="checkbox" defaultChecked={settings.is_insecure} /> Connect to ldap:// with no protection.
                Anyone on the network could read passwords.
              </label>
            </>
          )}
        </Form>
      )}
      {settings?.is_on && (
        <p className="muted">People who already have a password here keep using it until you edit them and choose their company account.</p>
      )}
    </section>
  );
}
