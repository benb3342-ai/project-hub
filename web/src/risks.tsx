// The risk register: what might go wrong, how much it matters, and what is being done about it.

import { useCallback, useEffect, useState } from "react";
import { type ItemRisk, type Risk, type RiskResponse, api, messageOf } from "./api";
import { assignableTo } from "./choices";
import { useProject } from "./project";
import { Link, navigate, withItem } from "./router";
import { TypeIcon } from "./type-icons";
import { ConfirmButton, Dialog, Field, Form, Problem, formatDate, textFrom, today } from "./ui";

const LIKELIHOODS = ["Rare", "Unlikely", "Possible", "Likely", "Almost certain"];
const IMPACTS = ["Tiny", "Small", "Moderate", "Major", "Severe"];
const RESPONSES: Record<RiskResponse, string> = {
  avoid: "Avoid it",
  reduce: "Make it less likely or less harmful",
  share: "Share it, such as with insurance or a supplier",
  accept: "Accept it",
};
const SHORT_RESPONSES: Record<RiskResponse, string> = { avoid: "Avoid", reduce: "Reduce", share: "Share", accept: "Accept" };
const STATUSES: Record<Risk["status"], string> = { open: "Open", happened: "It happened", closed: "Closed" };

/** How much a score matters, as a word that the colours go by. */
const levelOf = (score: number) => (score >= 15 ? "high" : score >= 6 ? "medium" : "low");

export function Score({ score }: { score: number }) {
  const level = levelOf(score);
  return (
    <span className={`risk-score ${level}`} role="img" aria-label={`${score} out of 25, ${level}`} title={`${score} out of 25, ${level}`}>
      {score}
    </span>
  );
}

/** A project's risks, kept up to date as the project reloads. */
export function useRisks() {
  const { project, items } = useProject();
  const [risks, setRisks] = useState<Risk[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const reload = useCallback(async () => setRisks(await api("GET", `/projects/${project.id}/risks`)), [project.id]);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  return { risks, problem, reload, setRisks };
}

export function Risks({ selected }: { selected: string }) {
  const { project, canEdit } = useProject();
  const { risks, problem, reload } = useRisks();
  const [isAdding, setAdding] = useState(false);
  const [isAll, setAll] = useState(false);
  /** The likelihood and impact to narrow the list to. */
  const [cell, setCell] = useState<[number, number] | null>(null);
  if (!risks) return <Problem message={problem} />;

  const base = `/p/${project.key}/risks`;
  const open = risks.filter((risk) => risk.status !== "closed");
  const shown = (isAll ? risks : open).filter((risk) => !cell || (risk.likelihood === cell[0] && risk.impact === cell[1]));
  const opened = risks.find((risk) => risk.id === Number(selected));
  return (
    <div className="page">
      <div className="toolbar">
        {canEdit && <button onClick={() => setAdding(true)}>Add risk</button>}
        {risks.length > open.length && (
          <label>
            <input type="checkbox" checked={isAll} onChange={(event) => setAll(event.target.checked)} /> Show closed risks
          </label>
        )}
        {risks.length > 0 && (
          <a className="button" href={`/api/projects/${project.id}/risks/export`} download>
            Save for Excel
          </a>
        )}
      </div>
      {risks.length === 0 ? (
        <p className="muted explanation">
          Nothing is written down yet. A risk is something that might go wrong, such as a late delivery. Say how likely it is and how much it would hurt, and the worst come
          to the top.
        </p>
      ) : (
        <>
          <Matrix risks={open} cell={cell} onChoose={setCell} />
          {shown.length === 0 && <p className="muted">There are no {isAll ? "" : "open "}risks to show.</p>}
          {shown.length > 0 && (
            <div className="table-scroll">
              <table className="lines risks">
                <thead>
                  <tr>
                    <th>Score</th>
                    <th>Risk</th>
                    <th>Owner</th>
                    <th>Response</th>
                    <th>Review on</th>
                    <th>Status</th>
                  </tr>
                </thead>
                <tbody>
                  {shown.map((risk) => (
                    <tr key={risk.id}>
                      <td>
                        <Score score={risk.score} />
                      </td>
                      <td className="risk-title">
                        <Link href={`${base}/${risk.id}`}>{risk.title}</Link>
                        {risk.items.length > 0 && <span className="muted"> {risk.items.map((item) => item.key).join(", ")}</span>}
                      </td>
                      <td>{risk.owner_name ?? <span className="muted">Nobody</span>}</td>
                      <td>{risk.response && SHORT_RESPONSES[risk.response]}</td>
                      <td className={risk.review_date && risk.review_date < today() && risk.status !== "closed" ? "overdue" : ""}>{risk.review_date && formatDate(risk.review_date)}</td>
                      <td>{STATUSES[risk.status]}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
      {isAdding && <RiskForm risk={null} onClose={() => setAdding(false)} onSaved={reload} />}
      {opened && <RiskForm key={opened.id} risk={opened} onClose={() => navigate(base)} onSaved={reload} />}
    </div>
  );
}

/** Counts the open risks by how likely they are and how much they would hurt. Each square narrows the list. */
function Matrix({ risks, cell, onChoose }: { risks: Risk[]; cell: [number, number] | null; onChoose: (cell: [number, number] | null) => void }) {
  return (
    <figure className="risk-matrix">
      <table aria-label="Open risks by likelihood and impact">
        <tbody>
          {[5, 4, 3, 2, 1].map((likelihood) => (
            <tr key={likelihood}>
              <th scope="row">{LIKELIHOODS[likelihood - 1]}</th>
              {[1, 2, 3, 4, 5].map((impact) => {
                const count = risks.filter((risk) => risk.likelihood === likelihood && risk.impact === impact).length;
                const isChosen = cell?.[0] === likelihood && cell[1] === impact;
                return (
                  <td key={impact} className={levelOf(likelihood * impact)}>
                    {count > 0 && (
                      <button
                        aria-pressed={isChosen}
                        aria-label={`${count} ${LIKELIHOODS[likelihood - 1]!.toLowerCase()} with ${IMPACTS[impact - 1]!.toLowerCase()} impact`}
                        onClick={() => onChoose(isChosen ? null : [likelihood, impact])}
                      >
                        {count}
                      </button>
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr>
            <td />
            {IMPACTS.map((impact) => (
              <th key={impact} scope="col">
                {impact}
              </th>
            ))}
          </tr>
        </tfoot>
      </table>
      <figcaption className="muted">{cell ? "Choose the same square again to see every risk." : "How likely, against how much it would hurt. Choose a number to see those risks."}</figcaption>
    </figure>
  );
}

/** Adds a risk, or shows one and changes it. `intervalId` is the Planning Interval a new one is for. */
export function RiskForm(props: { risk: Risk | null; intervalId?: number; onClose: () => void; onSaved: () => Promise<void> }) {
  const { risk, onClose } = props;
  const { project, items, canEdit, attempt } = useProject();
  const people = assignableTo(project);
  const scale = (name: "likelihood" | "impact", words: string[]) => (
    <select name={name} defaultValue={risk?.[name] ?? 3}>
      {words.map((word, index) => (
        <option key={word} value={index + 1}>
          {index + 1}. {word}
        </option>
      ))}
    </select>
  );
  const link = (method: "PUT" | "DELETE", itemId: number) =>
    attempt(async () => {
      await api(method, `/risks/${risk!.id}/items/${itemId}`);
      await props.onSaved();
    });
  return (
    <Dialog title={risk ? risk.title : "Add risk"} className="wide-dialog" onClose={onClose}>
      <fieldset disabled={!canEdit} className="plain">
        <Form
          submit={risk ? "Save" : "Add risk"}
          onCancel={onClose}
          onSubmit={async (data) => {
            const fields = {
              title: textFrom(data, "title"),
              description: textFrom(data, "description"),
              likelihood: Number(data.get("likelihood")),
              impact: Number(data.get("impact")),
              owner_id: Number(data.get("owner_id")) || null,
              response: textFrom(data, "response") || null,
              plan: textFrom(data, "plan"),
              review_date: textFrom(data, "review_date") || null,
              ...(risk && { status: textFrom(data, "status") }),
              ...(props.intervalId && { interval_id: props.intervalId }),
            };
            await (risk ? api("PATCH", `/risks/${risk.id}`, fields) : api("POST", `/projects/${project.id}/risks`, fields));
            await props.onSaved();
            onClose();
          }}
        >
          <Field label="What might go wrong">
            <input name="title" required maxLength={300} autoFocus={!risk} defaultValue={risk?.title} placeholder="The switches arrive late" />
          </Field>
          <Field label="More about it">
            <textarea name="description" rows={2} maxLength={5000} defaultValue={risk?.description} placeholder="Why it might happen, and what it would mean" />
          </Field>
          <div className="properties">
            <Field label="How likely">{scale("likelihood", LIKELIHOODS)}</Field>
            <Field label="How much it would hurt">{scale("impact", IMPACTS)}</Field>
            <Field label="Owner">
              <select name="owner_id" defaultValue={risk?.owner_id ?? ""}>
                <option value="">Nobody yet</option>
                {risk?.owner_id && !people.some((person) => person.id === risk.owner_id) && <option value={risk.owner_id}>{risk.owner_name}</option>}
                {people.map((person) => (
                  <option key={person.id} value={person.id}>
                    {person.name}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Look at it again on">
              <input name="review_date" type="date" defaultValue={risk?.review_date ?? ""} />
            </Field>
            <Field label="Response">
              <select name="response" defaultValue={risk?.response ?? ""}>
                <option value="">Not decided</option>
                {Object.entries(RESPONSES).map(([value, name]) => (
                  <option key={value} value={value}>
                    {name}
                  </option>
                ))}
              </select>
            </Field>
            {risk && (
              <Field label="Status">
                <select name="status" defaultValue={risk.status}>
                  {Object.entries(STATUSES).map(([value, name]) => (
                    <option key={value} value={value}>
                      {name}
                    </option>
                  ))}
                </select>
              </Field>
            )}
          </div>
          <Field label="Plan">
            <textarea name="plan" rows={2} maxLength={5000} defaultValue={risk?.plan} placeholder="What you are doing about it, and what you will do if it happens" />
          </Field>
        </Form>
      </fieldset>
      {risk && (
        <section>
          <h3>Work it affects, or that deals with it</h3>
          <ul className="files">
            {risk.items.map((item) => (
              <li key={item.id}>
                <TypeIcon {...item} />
                <Link href={item.key.startsWith(`${project.key}-`) ? withItem(item.key) : `/p/${item.key.split("-")[0]}/board?item=${item.key}`}>{item.key}</Link>
                <span>{item.title}</span>
                <span className="tag">{item.state_name}</span>
                {canEdit && (
                  <button className="quiet" aria-label={`Unlink ${item.key}`} onClick={() => link("DELETE", item.id)}>
                    ✕
                  </button>
                )}
              </li>
            ))}
          </ul>
          {canEdit && (
            <select aria-label="Link work to this risk" value="" onChange={(event) => link("PUT", Number(event.target.value))}>
              <option value="">Choose work to link to</option>
              {items
                .filter((item) => !risk.items.some((linked) => linked.id === item.id))
                .map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.key} {item.title}
                  </option>
                ))}
            </select>
          )}
          <p className="muted">
            Raised by {risk.created_by} on {formatDate(risk.raised_on)}
            {risk.interval_name && ` for ${risk.interval_name}`}.
          </p>
          {canEdit && (
            <ConfirmButton
              label="Delete risk"
              question="Delete this risk? This can't be undone. Closing it instead keeps the record."
              onConfirm={async () => {
                await api("DELETE", `/risks/${risk.id}`);
                await props.onSaved();
                onClose();
              }}
            />
          )}
        </section>
      )}
    </Dialog>
  );
}

/** The risks linked to a work item, in its panel. */
export function ItemRisks({ risks }: { risks: ItemRisk[] }) {
  const { project } = useProject();
  if (risks.length === 0) return null;
  return (
    <>
      <h3>Risks</h3>
      <ul className="files">
        {risks.map((risk) => (
          <li key={risk.id}>
            <Score score={risk.score} />
            <Link href={`/p/${project.key}/risks/${risk.id}`}>{risk.title}</Link>
            {risk.status !== "open" && <span className="tag">{STATUSES[risk.status]}</span>}
          </li>
        ))}
      </ul>
    </>
  );
}
