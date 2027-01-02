// Settings for the whole installation: people, skills, rates, holidays, company accounts, email, Git servers and backups.

import { useCallback, useEffect, useState } from "react";
import { type Account, type Skill, type SkillRate, api, messageOf } from "./api";
import { BackupSettings } from "./backups";
import { CompanyAccounts } from "./directory";
import { GitServers } from "./git";
import { Holidays } from "./holidays";
import { MailSettings } from "./mail";
import { Link } from "./router";
import { ConfirmButton, Dialog, Field, Form, type InstallationSettings, Problem, formatDate, textFrom, today, useMoney } from "./ui";

export function Admin({ account }: { account: Account }) {
  const [people, setPeople] = useState<Account[]>([]);
  const [skills, setSkills] = useState<Skill[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editingSkill, setEditingSkill] = useState<Skill | "new" | null>(null);
  const money = useMoney();
  const [version, setVersion] = useState("");
  useEffect(() => void api<InstallationSettings>("GET", "/settings").then((settings) => setVersion(settings.version), () => {}), []);
  const [editing, setEditing] = useState<Account | "new" | null>(null);

  const refresh = useCallback(async () => {
    const [latestPeople, latestSkills] = await Promise.all([api<Account[]>("GET", "/users"), api<Skill[]>("GET", "/skills")]);
    setPeople(latestPeople);
    setSkills(latestSkills);
  }, []);
  useEffect(() => void refresh().catch((cause) => setProblem(messageOf(cause))), [refresh]);

  return (
    <div className="page narrow">
      <h1>Admin</h1>
      <Problem message={problem} />
      <section>
        <h2>People</h2>
        <ul className="settings-list">
          {people.map((person) => (
            <li key={person.id}>
              <span className="grow">
                {person.name} <span className="muted">{person.email}</span>
              </span>
              {person.is_admin && <span className="tag">Administrator</span>}
              {person.is_two_step_on && <span className="tag">Two-step sign-in</span>}
              {person.is_from_directory && <span className="tag">Company account</span>}
              {person.is_gone && <span className="tag">No longer in the directory</span>}
              {!person.is_active && <span className="tag">Turned off</span>}
              <button onClick={() => setEditing(person)}>Edit</button>
            </li>
          ))}
        </ul>
        <button className="primary" onClick={() => setEditing("new")}>
          Add person
        </button>
      </section>

      <section>
        <h2>Skills and rates</h2>
        <p className="muted">
          The kinds of specialist your work needs, such as Network Engineer. Estimates copy these rates, so changing one here doesn't alter an
          estimate until someone asks it to use current rates. Project members see the rates in estimates; viewers never do.
        </p>
        <ul className="settings-list">
          {skills.map((skill) => (
            <li key={skill.id}>
              <span className="grow">{skill.name}</span>
              <span className="muted">
                {describeRates(skill, money)}
                {skill.rates?.some((rate) => rate.starts_on > today()) && ", changing soon"}
              </span>
              <button aria-label={`Edit ${skill.name}`} onClick={() => setEditingSkill(skill)}>
                Edit
              </button>
              <ConfirmButton
                label="Delete"
                question={`Delete the skill ${skill.name}? It will be taken off every work item.`}
                onConfirm={async () => {
                  await api("DELETE", `/skills/${skill.id}`);
                  await refresh();
                }}
              />
            </li>
          ))}
        </ul>
        <button className="primary" onClick={() => setEditingSkill("new")}>
          Add skill
        </button>
        <CurrencyChoice />
      </section>

      <Holidays />

      <CompanyAccounts onChanged={refresh} />

      <MailSettings account={account} />

      <GitServers />

      <BackupSettings />

      <section>
        <h2>Audit log</h2>
        <p className="muted">Who signed in, changed settings, or gave someone access.</p>
        <Link href="/admin/audit">Open the audit log</Link>
      </section>
      <p className="muted">{version && `Project Hub ${version}, free software under the GNU AGPL version 3.`}</p>

      {editing && (
        <PersonForm
          person={editing === "new" ? null : editing}
          isSelf={editing !== "new" && editing.id === account.id}
          onClose={() => setEditing(null)}
          skills={skills}
          people={people}
          onSaved={refresh}
        />
      )}
      {editingSkill && (
        <SkillForm
          // The latest copy, so that new rates show as soon as they are added.
          skill={editingSkill === "new" ? null : (skills.find((skill) => skill.id === editingSkill.id) ?? editingSkill)} onClose={() => setEditingSkill(null)} onSaved={refresh} />
      )}
    </div>
  );
}

/** Turns "55.50" into 5550, and an empty box into no rate at all. */
const toHundredths = (text: string) => (text === "" ? null : Math.round(Number(text) * 100));

const shownRate = (rate?: number | null) => (rate == null ? "" : (rate / 100).toFixed(2));

/** The three boxes for a skill's rates. */
function RateBoxes({ rates }: { rates?: Partial<Omit<SkillRate, "starts_on">> }) {
  return (
    <div className="pair">
      <Field label="Hourly rate">
        <input name="hourly_rate" type="number" min="0" step="0.01" defaultValue={shownRate(rates?.hourly_rate)} />
      </Field>
      <Field label="Day rate">
        <input name="day_rate" type="number" min="0" step="0.01" defaultValue={shownRate(rates?.day_rate)} />
      </Field>
      <Field label="Overtime, an hour">
        <input name="overtime_rate" type="number" min="0" step="0.01" defaultValue={shownRate(rates?.overtime_rate)} />
      </Field>
    </div>
  );
}

const ratesFrom = (data: FormData) => ({
  hourly_rate: toHundredths(textFrom(data, "hourly_rate")),
  day_rate: toHundredths(textFrom(data, "day_rate")),
  overtime_rate: toHundredths(textFrom(data, "overtime_rate")),
});

function SkillForm({ skill, onClose, onSaved }: { skill: Skill | null; onClose: () => void; onSaved: () => Promise<void> }) {
  const money = useMoney();
  const rates = skill?.rates ?? [];
  const current = rates.findLast((rate) => rate.starts_on <= today());
  async function save(data: FormData) {
    const fields = { name: textFrom(data, "name"), ...ratesFrom(data) };
    await (skill ? api("PATCH", `/skills/${skill.id}`, fields) : api("POST", "/skills", fields));
    await onSaved();
    onClose();
  }
  return (
    <Dialog title={skill ? `Edit ${skill.name}` : "Add skill"} onClose={onClose}>
      <Form submit={skill ? "Save" : "Add skill"} onSubmit={save} onCancel={onClose}>
        <Field label="Skill name">
          <input name="name" required maxLength={100} autoFocus defaultValue={skill?.name} />
        </Field>
        <RateBoxes rates={skill ?? undefined} />
        <p className="muted hint">
          Leave out any rate you don't have. Overtime costs the same as any other hour unless you give it a rate.
          {current?.starts_on && ` These have applied since ${formatDate(current.starts_on)}.`}
        </p>
      </Form>
      {skill && (
        <section aria-label="Rates by date">
          <h3>When rates change</h3>
          {rates.length > 1 && (
            <ul className="settings-list">
              {rates.map((rate) => (
                <li key={rate.starts_on}>
                  <span>{rate.starts_on ? `From ${formatDate(rate.starts_on)}` : "To begin with"}</span>
                  <span className="muted grow">{describeRates(rate, money)}</span>
                  {rate === current && <span className="tag">Now</span>}
                  {rate.starts_on && (
                    <ConfirmButton
                      label="Remove"
                      question={`Remove the rates from ${formatDate(rate.starts_on)}? The ones before carry on instead, and budgets change to match.`}
                      onConfirm={async () => {
                        await api("DELETE", `/skills/${skill.id}/rates/${rate.starts_on}`);
                        await onSaved();
                      }}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
          <Form
            submit="Add new rates"
            clearAfter
            onSubmit={async (data) => {
              await api("PUT", `/skills/${skill.id}/rates/${textFrom(data, "starts_on")}`, ratesFrom(data));
              await onSaved();
            }}
          >
            <Field label="New rates from">
              <input name="starts_on" type="date" required />
            </Field>
            <RateBoxes />
          </Form>
        </section>
      )}
    </Dialog>
  );
}

const describeRates = (rate: Partial<SkillRate>, money: (amount: number) => string) =>
  [
    rate.hourly_rate != null && `${money(rate.hourly_rate)} an hour`,
    rate.day_rate != null && `${money(rate.day_rate)} a day`,
    rate.overtime_rate != null && `${money(rate.overtime_rate)} an hour of overtime`,
  ]
    .filter(Boolean)
    .join(", ") || "No rate";

function CurrencyChoice() {
  const [settings, setSettings] = useState<InstallationSettings | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => void api<InstallationSettings>("GET", "/settings").then(setSettings, () => {}), []);
  if (!settings) return null;
  return (
    <>
      <label className="check currency">
        Currency
        <select
          value={settings.currency}
          onChange={async (event) => {
            try {
              await api("PATCH", "/settings", { currency: event.target.value });
              window.location.reload();
            } catch (cause) {
              setProblem(messageOf(cause));
            }
          }}
        >
          {settings.currencies.map((currency) => (
            <option key={currency}>{currency}</option>
          ))}
        </select>
        <span className="muted">Changes the symbol only. Amounts aren't converted.</span>
      </label>
      <Problem message={problem} />
    </>
  );
}

function PersonForm(props: { person: Account | null; isSelf: boolean; skills: Skill[]; people: Account[]; onClose: () => void; onSaved: () => Promise<void> }) {
  const { person, isSelf, onClose } = props;
  const [isDirectoryOn, setIsDirectoryOn] = useState(false);
  useEffect(() => void api<{ is_directory_on: boolean }>("GET", "/status").then((status) => setIsDirectoryOn(status.is_directory_on), () => {}), []);
  const [isFromDirectory, setIsFromDirectory] = useState(person?.is_from_directory ?? false);
  const [isAdmin, setIsAdmin] = useState(person?.is_admin ?? false);
  // Administrators keep a password here as well, for when the directory can't be reached.
  const needsPassword = !isFromDirectory || isAdmin;
  async function save(data: FormData) {
    const password = textFrom(data, "password");
    const fields = {
      name: textFrom(data, "name"),
      email: textFrom(data, "email"),
      ...(password && { password }),
      // Nobody can remove their own access, so those boxes aren't shown.
      ...(!isSelf && { is_admin: isAdmin }),
      is_from_directory: isFromDirectory,
      ...(person && { skill_ids: data.getAll("skill_ids").map(Number), approver_id: Number(data.get("approver_id")) }),
      ...(person && !isSelf && { is_active: data.has("is_active") }),
      turn_off_two_step: data.has("turn_off_two_step"),
    };
    await (person ? api("PATCH", `/users/${person.id}`, fields) : api("POST", "/users", fields));
    await props.onSaved();
    onClose();
  }
  return (
    <Dialog title={person ? `Edit ${person.name}` : "Add person"} onClose={onClose}>
      <Form submit={person ? "Save" : "Add person"} onSubmit={save} onCancel={onClose}>
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={person?.name} />
        </Field>
        <Field label="Email address">
          <input name="email" type="email" required defaultValue={person?.email} />
        </Field>
        {(isDirectoryOn || person?.is_from_directory) && (
          <label className="check">
            <input type="checkbox" checked={isFromDirectory} onChange={(event) => setIsFromDirectory(event.target.checked)} /> Signs in with their
            company account
          </label>
        )}
        {!isSelf && needsPassword && (
          <Field
            label={person?.is_password_here ? "New password (leave empty to keep the current one)" : "First password"}
            hint={
              isFromDirectory
                ? "At least 10 characters. An administrator needs one here too, for when the company directory can't be reached."
                : "At least 10 characters. Give it to them privately, and ask them to change it."
            }
          >
            <input name="password" type="password" required={!person?.is_password_here} minLength={10} autoComplete="new-password" />
          </Field>
        )}
        {person && props.skills.length > 0 && (
          <fieldset>
            <legend>Skills</legend>
            <div className="checks">
              {props.skills.map((skill) => (
                <label key={skill.id}>
                  <input name="skill_ids" type="checkbox" value={skill.id} defaultChecked={person.skill_ids?.includes(skill.id)} /> {skill.name}
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {person && (
          <Field label="Who approves their time" hint="They send this person each week of their time to sign off.">
            <select name="approver_id" defaultValue={person.approver_id ?? ""}>
              <option value="">Nobody has to</option>
              {props.people
                .filter((other) => other.id !== person.id && (other.is_active || other.id === person.approver_id))
                .map((other) => (
                  <option key={other.id} value={other.id}>
                    {other.name}
                  </option>
                ))}
            </select>
          </Field>
        )}
        {!isSelf && (
          <label className="check">
            <input type="checkbox" checked={isAdmin} onChange={(event) => setIsAdmin(event.target.checked)} /> Administrator: can see every project and manage accounts
          </label>
        )}
        {person && !isSelf && (
          <label className="check">
            <input name="is_active" type="checkbox" defaultChecked={person.is_active} /> Can sign in
          </label>
        )}
        {person?.is_two_step_on && !isSelf && (
          <label className="check">
            <input name="turn_off_two_step" type="checkbox" /> Turn off two-step sign-in, because they have lost their phone
          </label>
        )}
      </Form>
    </Dialog>
  );
}
