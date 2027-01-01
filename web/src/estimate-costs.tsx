// The parts of an estimate beyond its tasks: other costs, and how everything adds up to the total.

import { useState } from "react";
import { type Named, api } from "./api";
import type { Estimate } from "./estimates";
import { ConfirmButton, Dialog, Field, Form, textFrom } from "./ui";

export const COST_KINDS = { material: "Materials", licence: "Licences", travel: "Travel", other: "Other" };

/** Something to buy. Money is in hundredths, such as pence. */
export interface Cost extends Named {
  kind: keyof typeof COST_KINDS;
  phase: string;
  basis: string;
  quantity: number;
  /** What the quantity counts, such as miles. Often empty. */
  unit: string;
  unit_cost: number;
  cost: number;
}

type Money = (amount: number) => string;

const number = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

/** How many there are, such as "120 miles". */
export const quantityOf = ({ quantity, unit }: Cost) => `${number.format(quantity)} ${unit}`.trim();

export function OtherCosts(props: { estimate: Estimate; money: Money; isDraft: boolean; onChanged: () => Promise<void> }) {
  const { estimate, money, isDraft } = props;
  const [editing, setEditing] = useState<Cost | "new" | null>(null);
  if (!isDraft && estimate.costs.length === 0) return null;
  return (
    <section aria-label="Other costs">
      <h3>Other costs</h3>
      {estimate.costs.length === 0 ? (
        <p className="muted">Add anything you have to pay for that isn't hours, such as hardware, licences or mileage.</p>
      ) : (
        <div className="table-scroll">
          <table className="lines">
            <thead>
              <tr>
                <th>Cost</th>
                <th>Kind</th>
                <th className="number">Quantity</th>
                <th className="number">Each</th>
                <th className="number">Cost</th>
                <th aria-label="Actions" />
              </tr>
            </thead>
            <tbody>
              {estimate.costs.map((cost) => (
                <tr key={cost.id}>
                  <td className="task">
                    {cost.name} {cost.phase && <span className="tag">{cost.phase}</span>}
                    {cost.basis && <div className="muted">{cost.basis}</div>}
                  </td>
                  <td>{COST_KINDS[cost.kind]}</td>
                  <td className="number">{quantityOf(cost)}</td>
                  <td className="number">{money(cost.unit_cost)}</td>
                  <td className="number">{money(cost.cost)}</td>
                  <td>
                    {isDraft && (
                      <button className="quiet" aria-label={`Edit ${cost.name}`} onClick={() => setEditing(cost)}>
                        Edit
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {isDraft && <button onClick={() => setEditing("new")}>Add other cost</button>}
      {editing && (
        <CostForm
          estimate={estimate}
          cost={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={async () => {
            await props.onChanged();
            setEditing(null);
          }}
        />
      )}
    </section>
  );
}

function CostForm(props: { estimate: Estimate; cost: Cost | null; onClose: () => void; onSaved: () => Promise<void> }) {
  const { estimate, cost, onClose } = props;
  const phases = [...new Set([...estimate.lines, ...estimate.costs].map((other) => other.phase).filter(Boolean))];

  async function save(data: FormData) {
    const fields = {
      kind: textFrom(data, "kind"),
      name: textFrom(data, "name"),
      phase: textFrom(data, "phase"),
      basis: textFrom(data, "basis"),
      quantity: Number(data.get("quantity")),
      unit: textFrom(data, "unit"),
      unit_cost: Math.round(Number(data.get("unit_cost")) * 100),
    };
    await (cost ? api("PATCH", `/estimate-costs/${cost.id}`, fields) : api("POST", `/estimates/${estimate.id}/costs`, fields));
    await props.onSaved();
  }

  return (
    <Dialog title={cost ? "Edit cost" : "Add other cost"} onClose={onClose}>
      <Form submit={cost ? "Save" : "Add cost"} onSubmit={save} onCancel={onClose}>
        <Field label="What it is">
          <input name="name" required maxLength={250} autoFocus defaultValue={cost?.name} placeholder="Firewall, or Mileage to site" />
        </Field>
        <div className="pair">
          <Field label="Kind">
            <select name="kind" defaultValue={cost?.kind}>
              {Object.entries(COST_KINDS).map(([kind, name]) => (
                <option key={kind} value={kind}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Cost of each">
            <input name="unit_cost" type="number" min="0" step="0.01" required defaultValue={cost ? (cost.unit_cost / 100).toFixed(2) : undefined} />
          </Field>
        </div>
        <div className="pair">
          <Field label="Quantity">
            <input name="quantity" type="number" min="0" step="any" required defaultValue={cost?.quantity ?? 1} />
          </Field>
          <Field label="Unit (optional)">
            <input name="unit" maxLength={30} defaultValue={cost?.unit} placeholder="miles" />
          </Field>
        </div>
        <Field label="Phase (optional)">
          <input name="phase" maxLength={100} list="cost-phases" defaultValue={cost?.phase} />
          <datalist id="cost-phases">
            {phases.map((phase) => (
              <option key={phase} value={phase} />
            ))}
          </datalist>
        </Field>
        <Field label="Basis (optional)" hint="Where the price came from, such as a supplier's quote.">
          <textarea name="basis" rows={2} defaultValue={cost?.basis} />
        </Field>
      </Form>
      {cost && (
        <ConfirmButton
          label="Delete cost"
          question={`Delete "${cost.name}" from this estimate?`}
          onConfirm={async () => {
            await api("DELETE", `/estimate-costs/${cost.id}`);
            await props.onSaved();
          }}
        />
      )}
    </Dialog>
  );
}

/** The parts of the total, in the order they are added. */
export function breakdownOf(estimate: Estimate): { name: string; amount: number; isSum?: boolean }[] {
  const { labour_cost, other_cost, contingency, contingency_cost, margin, margin_cost, cost } = estimate;
  const hasExtras = contingency > 0 || margin > 0;
  return [
    { name: "Hours", amount: labour_cost },
    ...(estimate.costs.length > 0 ? [{ name: "Other costs", amount: other_cost }] : []),
    ...(hasExtras && estimate.costs.length > 0 ? [{ name: "Before contingency and margin", amount: labour_cost + other_cost, isSum: true }] : []),
    ...(contingency > 0 ? [{ name: `Contingency, ${number.format(contingency)}%`, amount: contingency_cost }] : []),
    ...(margin > 0 ? [{ name: `Margin, ${number.format(margin)}%`, amount: margin_cost }] : []),
    { name: "Total", amount: cost, isSum: true },
  ];
}

export function Breakdown({ estimate, money }: { estimate: Estimate; money: Money }) {
  return (
    <table className="breakdown">
      <tbody>
        {breakdownOf(estimate).map(({ name, amount, isSum }) => (
          <tr key={name} className={isSum ? "sum" : ""}>
            <th scope="row">{name}</th>
            <td className="number">{money(amount)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Adds up the estimate, and lets people set the percentages on top. */
export function AddingUp(props: { estimate: Estimate; money: Money; isDraft: boolean; onChanged: () => Promise<void> }) {
  const { estimate, isDraft } = props;
  const [isEditing, setEditing] = useState(false);
  return (
    <section aria-label="How it adds up">
      <h3>How it adds up</h3>
      <Breakdown estimate={estimate} money={props.money} />
      {isDraft && <button onClick={() => setEditing(true)}>Contingency and margin</button>}
      {isEditing && (
        <Dialog title="Contingency and margin" onClose={() => setEditing(false)}>
          <Form
            submit="Save"
            onCancel={() => setEditing(false)}
            onSubmit={async (data) => {
              const { name, assumptions } = estimate;
              const fields = { name, assumptions, contingency: Number(data.get("contingency")), margin: Number(data.get("margin")) };
              await api("PATCH", `/estimates/${estimate.id}`, fields);
              await props.onChanged();
              setEditing(false);
            }}
          >
            <Field label="Contingency (%)" hint="For risk. Added to the cost of the hours and everything else.">
              <input name="contingency" type="number" min="0" max="500" step="any" required autoFocus defaultValue={estimate.contingency} />
            </Field>
            <Field label="Margin (%)" hint="For profit. Added on top, after the contingency. 20% on £100 makes £120.">
              <input name="margin" type="number" min="0" max="500" step="any" required defaultValue={estimate.margin} />
            </Field>
          </Form>
        </Dialog>
      )}
    </section>
  );
}
