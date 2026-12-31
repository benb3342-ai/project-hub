// What each team aims to achieve in a Planning Interval, and how much of that value it delivered.

import { useState } from "react";
import { type Interval, type Team, api } from "./api";
import type { Objective } from "./planning";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, textFrom } from "./ui";

/**
 * Business value planned and delivered. Uncommitted objectives aren't promised, so they add nothing to
 * the plan, but they do count once delivered. That means a team can pass 100%.
 */
function totals(objectives: Objective[]) {
  const sum = (values: (number | null)[]) => values.reduce<number>((total, value) => total + (value ?? 0), 0);
  const planned = sum(objectives.filter((objective) => objective.is_committed).map((objective) => objective.planned_value));
  const delivered = sum(objectives.map((objective) => objective.actual_value));
  const isScored = objectives.some((objective) => objective.actual_value !== null);
  return { planned, delivered, percent: isScored && planned > 0 ? `${Math.round((delivered / planned) * 100)}%` : "Not scored yet" };
}

export function Objectives({ interval, objectives }: { interval: Interval; objectives: Objective[] }) {
  const { project, canEdit } = useProject();
  const [dialog, setDialog] = useState<{ team: Team; objective?: Objective } | null>(null);
  const here = objectives.filter((objective) => objective.interval_id === interval.id);
  const overall = totals(here);

  return (
    <div className="page">
      <dl className="figures">
        <Figure name="Value planned" value={overall.planned} />
        <Figure name="Value delivered" value={overall.delivered} />
        <Figure name="Delivered against plan" value={overall.percent} />
      </dl>
      <p className="muted">
        Score each objective's business value from 1 to 10 when you plan it, and again when the interval ends. Uncommitted objectives only
        count once they're delivered.
      </p>
      {project.teams.map((team) => {
        const own = here.filter((objective) => objective.team_id === team.id);
        return (
          <section key={team.id} aria-label={team.name}>
            <div className="page-header">
              <h2>{team.name}</h2>
              <span className="muted">{own.length > 0 && totals(own).percent}</span>
              <span className="space" />
              {canEdit && <button onClick={() => setDialog({ team })}>Add objective</button>}
            </div>
            {own.length === 0 ? (
              <p className="muted">No objectives yet.</p>
            ) : (
              <table className="lines">
                <thead>
                  <tr>
                    <th>Objective</th>
                    <th className="number">Planned</th>
                    <th className="number">Delivered</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {own.map((objective) => (
                    <tr key={objective.id}>
                      <td className="task">
                        {objective.description} {!objective.is_committed && <span className="tag">Uncommitted</span>}
                      </td>
                      <td className="number">{objective.planned_value ?? "–"}</td>
                      <td className="number">{objective.actual_value ?? "–"}</td>
                      <td className="number">
                        {canEdit && (
                          <button className="quiet" aria-label={`Edit ${objective.description}`} onClick={() => setDialog({ team, objective })}>
                            Edit
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>
        );
      })}
      {dialog && <ObjectiveForm interval={interval} {...dialog} onClose={() => setDialog(null)} />}
    </div>
  );
}

function Figure({ name, value }: { name: string; value: string | number }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{value}</dd>
    </div>
  );
}

/** Adds an objective for a team, or edits the one given. */
function ObjectiveForm(props: { interval: Interval; team: Team; objective?: Objective; onClose: () => void }) {
  const { interval, team, objective, onClose } = props;
  const { refresh } = useProject();
  const score = (data: FormData, name: string) => (data.get(name) ? Number(data.get(name)) : null);
  return (
    <Dialog title={objective ? "Edit objective" : `Add an objective for ${team.name}`} onClose={onClose}>
      <Form
        submit={objective ? "Save" : "Add objective"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = {
            description: textFrom(data, "description"),
            is_committed: data.has("is_committed"),
            planned_value: score(data, "planned_value"),
            actual_value: score(data, "actual_value"),
          };
          await (objective
            ? api("PATCH", `/objectives/${objective.id}`, fields)
            : api("POST", `/intervals/${interval.id}/objectives`, { ...fields, team_id: team.id }));
          await refresh();
          onClose();
        }}
      >
        <Field label="Objective">
          <textarea name="description" rows={3} required maxLength={500} autoFocus defaultValue={objective?.description} />
        </Field>
        <label className="check">
          <input name="is_committed" type="checkbox" defaultChecked={objective?.is_committed ?? true} />
          <span>The team commits to this</span>
        </label>
        <div className="pair">
          <Field label="Value planned">
            <Score name="planned_value" from={1} value={objective?.planned_value} />
          </Field>
          {objective && (
            <Field label="Value delivered">
              <Score name="actual_value" from={0} value={objective.actual_value} />
            </Field>
          )}
        </div>
      </Form>
      {objective && (
        <ConfirmButton
          label="Delete objective"
          question="Delete this objective? This can't be undone."
          onConfirm={async () => {
            await api("DELETE", `/objectives/${objective.id}`);
            await refresh();
            onClose();
          }}
        />
      )}
    </Dialog>
  );
}

function Score({ name, from, value }: { name: string; from: number; value?: number | null }) {
  const options = Array.from({ length: 11 - from }, (_, index) => from + index);
  return (
    <select name={name} defaultValue={value ?? ""}>
      <option value="">Not scored</option>
      {options.map((option) => (
        <option key={option} value={option}>
          {option}
        </option>
      ))}
    </select>
  );
}
