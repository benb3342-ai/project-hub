// The ROAM board from SAFe: the teams go through a Planning Interval's risks together, and agree where each stands.

import { useState } from "react";
import { type Interval, type Risk, type Roam, api } from "./api";
import { dragProps, useDropList } from "./drag";
import { useProject } from "./project";
import { RiskForm, Score, useRisks } from "./risks";
import { Avatar, Form, Problem, textFrom } from "./ui";

const COLUMNS: [Roam | null, string, string][] = [
  [null, "To discuss", "Nobody has agreed what to do yet."],
  ["resolved", "Resolved", "It isn't a risk any more. This closes it."],
  ["owned", "Owned", "Someone has taken it on, and will deal with it."],
  ["accepted", "Accepted", "Nothing more can be done, so you live with it."],
  ["mitigated", "Mitigated", "There is a plan that makes it less likely or less harmful."],
];

export function RoamBoard({ interval }: { interval: Interval }) {
  const { project, canEdit, attempt } = useProject();
  const { risks, problem, reload, setRisks } = useRisks();
  const [opened, setOpened] = useState<number | null>(null);
  if (!risks) return <Problem message={problem} />;
  const ours = risks.filter((risk) => risk.interval_id === interval.id);
  const others = risks.filter((risk) => risk.status !== "closed" && risk.interval_id !== interval.id);
  const risk = risks.find((one) => one.id === opened);

  const change = (id: number, fields: object) =>
    attempt(async () => {
      await api("PATCH", `/risks/${id}`, fields);
      await reload();
    });
  function move(card: Risk, roam: Roam | null) {
    if (card.roam === roam) return;
    // Shown straight away. The reload afterwards corrects it if the server refused.
    setRisks(risks!.map((one) => (one.id === card.id ? { ...one, roam } : one)));
    void change(card.id, { roam });
  }

  return (
    <>
      <p className="muted" id="how-to-move">
        {canEdit ? "Drag each risk to where the teams agree it belongs, or choose the column on the card." : "What the teams agreed about each risk."}
      </p>
      <div className="retro roam">
        {COLUMNS.map(([roam, title, hint]) => (
          <Column key={title} title={title} hint={hint} risks={ours.filter((one) => one.roam === roam)} onMove={(card) => move(card, roam)} onChoose={move} onOpen={setOpened} />
        ))}
      </div>
      {canEdit && (
        <div className="roam-add">
          <Form
            className="inline-form"
            submit="Add risk"
            clearAfter
            onSubmit={async (data) => {
              await api("POST", `/projects/${project.id}/risks`, { title: textFrom(data, "title"), interval_id: interval.id });
              await reload();
            }}
          >
            <input name="title" required maxLength={300} aria-label="New risk" placeholder="What might go wrong in this Planning Interval?" />
          </Form>
          {others.length > 0 && (
            <select aria-label="Bring in a risk from the register" value="" onChange={(event) => change(Number(event.target.value), { interval_id: interval.id, roam: null })}>
              <option value="">Bring in a risk from the register</option>
              {others.map((one) => (
                <option key={one.id} value={one.id}>
                  {one.title}
                </option>
              ))}
            </select>
          )}
        </div>
      )}
      {risk && <RiskForm key={risk.id} risk={risk} onClose={() => setOpened(null)} onSaved={reload} />}
    </>
  );
}

function Column(props: {
  title: string;
  hint: string;
  risks: Risk[];
  onMove: (risk: Risk) => void;
  onChoose: (risk: Risk, roam: Roam | null) => void;
  onOpen: (id: number) => void;
}) {
  const { title, risks } = props;
  const { canEdit } = useProject();
  const { target, listProps } = useDropList(risks, props.onMove);
  return (
    <section aria-label={title}>
      <h2 title={props.hint}>
        {title} <span className="muted">{risks.length}</span>
      </h2>
      <ul className={`column ${target === undefined ? "" : "drop-end"}`} aria-label={title} {...listProps}>
        {risks.map((risk) => (
          <li key={risk.id} data-item={risk.id} className="card" tabIndex={canEdit ? 0 : undefined} aria-describedby={canEdit ? "how-to-move" : undefined} {...dragProps(risk, canEdit, risk.title)}>
            <span className="card-text">{risk.title}</span>
            <div className="card-end">
              <Score score={risk.score} />
              {risk.owner_name && <Avatar name={risk.owner_name} />}
              <span className="space" />
              {canEdit && (
                <select aria-label={`Where ${risk.title} stands`} value={risk.roam ?? ""} onChange={(event) => props.onChoose(risk, (event.target.value as Roam) || null)}>
                  {COLUMNS.map(([value, name]) => (
                    <option key={name} value={value ?? ""}>
                      {name}
                    </option>
                  ))}
                </select>
              )}
              <button className="quiet" aria-label={`Open ${risk.title}`} onClick={() => props.onOpen(risk.id)}>
                Open
              </button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}
