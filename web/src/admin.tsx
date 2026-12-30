// Settings for the whole installation: people, skills and backups.

import { useCallback, useEffect, useState } from "react";
import { type Account, type Named, api, messageOf } from "./api";
import { ConfirmButton, Dialog, Field, Form, Problem, textFrom } from "./ui";

export function Admin({ account }: { account: Account }) {
  const [people, setPeople] = useState<Account[]>([]);
  const [skills, setSkills] = useState<Named[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<Account | "new" | null>(null);

  const refresh = useCallback(async () => {
    const [latestPeople, latestSkills] = await Promise.all([api<Account[]>("GET", "/users"), api<Named[]>("GET", "/skills")]);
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
        <h2>Skills</h2>
        <p className="muted">The kinds of specialist your work needs, such as Network Engineer. Work items can say which one they need.</p>
        <ul className="settings-list">
          {skills.map((skill) => (
            <li key={skill.id}>
              <span className="grow">{skill.name}</span>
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
        <Form
          className="inline-form"
          submit="Add skill"
          clearAfter
          onSubmit={async (data) => {
            await api("POST", "/skills", { name: textFrom(data, "name") });
            await refresh();
          }}
        >
          <input name="name" required maxLength={100} placeholder="Skill name" aria-label="Skill name" />
        </Form>
      </section>

      <section>
        <h2>Backup</h2>
        <p>
          A backup holds everything: projects, accounts and attached files. Keep it somewhere safe and private. To load it on another server, run{" "}
          <code>project-hub restore</code>.
        </p>
        <a className="button" href="/api/admin/backup" download>
          Download a backup
        </a>
      </section>

      {editing && (
        <PersonForm
          person={editing === "new" ? null : editing}
          isSelf={editing !== "new" && editing.id === account.id}
          onClose={() => setEditing(null)}
          onSaved={refresh}
        />
      )}
    </div>
  );
}

function PersonForm(props: { person: Account | null; isSelf: boolean; onClose: () => void; onSaved: () => Promise<void> }) {
  const { person, isSelf, onClose } = props;
  async function save(data: FormData) {
    const password = textFrom(data, "password");
    const fields = {
      name: textFrom(data, "name"),
      email: textFrom(data, "email"),
      ...(password && { password }),
      // Nobody can remove their own access, so those boxes aren't shown.
      ...(!isSelf && { is_admin: data.has("is_admin") }),
      ...(person && !isSelf && { is_active: data.has("is_active") }),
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
        {!isSelf && (
          <Field
            label={person ? "New password (leave empty to keep the current one)" : "First password"}
            hint="At least 10 characters. Give it to them privately, and ask them to change it."
          >
            <input name="password" type="password" required={!person} minLength={10} autoComplete="new-password" />
          </Field>
        )}
        {!isSelf && (
          <label className="check">
            <input name="is_admin" type="checkbox" defaultChecked={person?.is_admin} /> Administrator: can see every project and manage accounts
          </label>
        )}
        {person && !isSelf && (
          <label className="check">
            <input name="is_active" type="checkbox" defaultChecked={person.is_active} /> Can sign in
          </label>
        )}
      </Form>
    </Dialog>
  );
}
