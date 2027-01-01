// Adds a panel to the dashboard, or changes one.

import { useState } from "react";
import { type Measure, type Panel, type PanelKind, type PanelSettings, api } from "./api";
import { GROUPS, KINDS, LISTS, PERIODS, settingsOf } from "./panels";
import { useProject } from "./project";
import { MEASURES } from "./times";
import { Dialog, Field, Form, textFrom } from "./ui";

/** Which choices each kind of panel has. */
const CHOICES: Record<PanelKind, (keyof PanelSettings)[]> = {
  numbers: [],
  count: ["group"],
  list: ["list"],
  milestones: [],
  burndown: ["team_id"],
  velocity: ["team_id"],
  flow: ["days", "team_id"],
  times: ["measure", "days", "team_id"],
};

const MEASURE_NAMES: Record<Measure, string> = {
  cycle: `${MEASURES.cycle.name}, from when work was ${MEASURES.cycle.from}`,
  lead: `${MEASURES.lead.name}, from when work was ${MEASURES.lead.from}`,
};

export function PanelForm({ panel, onClose }: { panel: Panel | null; onClose: () => void }) {
  const { project, refresh } = useProject();
  const [kind, setKind] = useState<PanelKind>(panel?.kind ?? "count");
  const chosen = settingsOf(panel?.settings ?? {});
  const [list, setList] = useState<keyof typeof LISTS>(chosen.list);
  const shared = project.views.filter((view) => view.is_shared);
  const has = (choice: keyof PanelSettings) => CHOICES[kind].includes(choice);
  // A single team's charts always have one. The others can cover every team.
  const isOneTeam = kind === "burndown" || kind === "velocity";

  async function save(data: FormData) {
    const number = (name: string) => Number(data.get(name)) || undefined;
    const word = (name: string) => (data.get(name) as string | null) ?? undefined;
    const settings = { team_id: number("team_id"), days: number("days"), group: word("group"), list: word("list"), view_id: number("view_id"), measure: word("measure") };
    const fields = { kind, title: textFrom(data, "title"), is_wide: data.has("is_wide"), settings };
    if (panel) await api("PATCH", `/panels/${panel.id}`, fields);
    else await api("POST", `/projects/${project.id}/panels`, fields);
    await refresh();
    onClose();
  }

  const select = (name: string, label: string, value: string | number | undefined, options: [string | number, string][]) => (
    <Field label={label}>
      <select name={name} defaultValue={value}>
        {options.map(([option, words]) => (
          <option key={option} value={option}>
            {words}
          </option>
        ))}
      </select>
    </Field>
  );

  return (
    <Dialog title={panel ? "Edit panel" : "Add a panel"} onClose={onClose}>
      <Form submit={panel ? "Save" : "Add panel"} onSubmit={save} onCancel={onClose}>
        <Field label="Show" hint={KINDS[kind].about}>
          <select value={kind} onChange={(event) => setKind(event.target.value as PanelKind)}>
            {Object.entries(KINDS).map(([value, { name }]) => (
              <option key={value} value={value}>
                {name}
              </option>
            ))}
          </select>
        </Field>
        {has("group") && select("group", "Count by", chosen.group, Object.entries(GROUPS).map(([value, name]) => [value, name[0]!.toUpperCase() + name.slice(1)]))}
        {has("list") && (
          <Field label="Work to list" hint={list === "mine" ? "Each person sees their own work here." : undefined}>
            <select name="list" value={list} onChange={(event) => setList(event.target.value as keyof typeof LISTS)}>
              {Object.entries(LISTS).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
        )}
        {has("list") &&
          list === "view" &&
          (shared.length > 0 ? (
            select("view_id", "View", chosen.view_id, shared.map((view) => [view.id, view.name]))
          ) : (
            <p className="muted">No views are shared yet. Filter the board, backlog or table, then save that as a view and share it with the project.</p>
          ))}
        {has("measure") && select("measure", "Measure", chosen.measure, Object.entries(MEASURE_NAMES))}
        {has("days") && select("days", "Period", chosen.days, PERIODS)}
        {has("team_id") &&
          project.teams.length > 1 &&
          select("team_id", "Team", chosen.team_id, [...(isOneTeam ? [] : [["", "Every team"] as [string, string]]), ...project.teams.map((team): [number, string] => [team.id, team.name])])}
        <Field label="Name (optional)" hint="Leave it empty to use the usual name.">
          <input name="title" maxLength={100} defaultValue={panel?.title} />
        </Field>
        <label className="check">
          <input type="checkbox" name="is_wide" defaultChecked={panel?.is_wide} />
          Use the full width
        </label>
      </Form>
    </Dialog>
  );
}
