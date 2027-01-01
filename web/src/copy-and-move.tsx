// Copying a work item, and moving one to another project.

import { useEffect, useState } from "react";
import { type FullItem, type Item, type ProjectSummary, api, messageOf } from "./api";
import { useProject } from "./project";
import { navigate, withItem } from "./router";
import { Dialog, Field, Form, Problem, addressOf, textFrom } from "./ui";

/** How much work is inside a work item, at any depth. */
function countInside(item: Item, items: Item[]): number {
  const children = items.filter((other) => other.parent_id === item.id);
  return children.reduce((total, child) => total + 1 + countInside(child, items), 0);
}

function WithChildren(props: { verb: string; count: number; isOn: boolean; onChange: (isOn: boolean) => void }) {
  if (props.count === 0) return null;
  return (
    <label className="check">
      <input type="checkbox" checked={props.isOn} onChange={(event) => props.onChange(event.target.checked)} />
      {props.verb} the {props.count === 1 ? "work item" : `${props.count} work items`} inside it too
    </label>
  );
}

export function CopyItem({ item, onClose }: { item: FullItem; onClose: () => void }) {
  const { items, refresh } = useProject();
  const inside = countInside(item, items);
  const [withChildren, setWithChildren] = useState(inside > 0);
  return (
    <Dialog title={`Copy ${item.key}`} className="details-dialog" onClose={onClose}>
      <Form
        submit="Copy"
        onCancel={onClose}
        onSubmit={async (data) => {
          const { key } = await api<FullItem>("POST", `/items/${item.id}/copy`, { title: textFrom(data, "title"), with_children: withChildren });
          await refresh();
          onClose();
          navigate(withItem(key));
        }}
      >
        <Field label="Title of the copy">
          <input name="title" required maxLength={300} autoFocus defaultValue={`${item.title.slice(0, 293)} (copy)`} />
        </Field>
        <WithChildren verb="Copy" count={inside} isOn={withChildren} onChange={setWithChildren} />
        <p className="muted">
          The copy has the same details, dates and files. It starts in the first column with nothing ticked off. Comments, recorded time and history stay
          with the original.
        </p>
      </Form>
    </Dialog>
  );
}

interface Transfer {
  /** What the work item is called after the move. */
  key: string;
  /** A sentence for each thing that has to change. */
  changes: string[];
}

export function MoveItem({ item, onClose }: { item: FullItem; onClose: () => void }) {
  const { project, projects, items } = useProject();
  const choices = projects.filter((other) => other.id !== project.id && other.role !== "viewer" && !other.is_archived);
  const inside = countInside(item, items);
  const [to, setTo] = useState<ProjectSummary | null>(null);
  const [withChildren, setWithChildren] = useState(inside > 0);
  const [expected, setExpected] = useState<Transfer | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const send = (isCheck: boolean) =>
    api<Transfer>("POST", `/items/${item.id}/transfer`, { project_id: to!.id, with_children: withChildren, is_check: isCheck });

  // Ask the server what would change, so that nothing is a surprise.
  useEffect(() => {
    setExpected(null);
    setProblem(null);
    if (!to) return;
    let isLatest = true;
    send(true).then(
      (answer) => isLatest && setExpected(answer),
      (cause) => isLatest && setProblem(messageOf(cause)),
    );
    return () => void (isLatest = false);
  }, [to, withChildren]);

  if (choices.length === 0) {
    return (
      <Dialog title={`Move ${item.key}`} onClose={onClose}>
        <p>There is no other project where you can add work.</p>
        <div className="buttons">
          <button onClick={onClose}>Close</button>
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog title={`Move ${item.key} to another project`} className="details-dialog" onClose={onClose}>
      <Form
        submit="Move"
        onCancel={onClose}
        onSubmit={async () => {
          if (!to) return;
          const { key } = await send(false);
          onClose();
          navigate(addressOf(key));
        }}
      >
        <Field label="Project">
          <select required autoFocus value={to?.id ?? ""} onChange={(event) => setTo(choices.find((other) => other.id === Number(event.target.value)) ?? null)}>
            <option value="">Choose a project</option>
            {choices.map((other) => (
              <option key={other.id} value={other.id}>
                {other.key} {other.name}
              </option>
            ))}
          </select>
        </Field>
        <WithChildren verb="Move" count={inside} isOn={withChildren} onChange={setWithChildren} />
        <p className="muted">Comments, files, recorded time and history go with it. Links to {item.key} keep working.</p>
        <Problem message={problem} />
        {expected && expected.changes.length > 0 && (
          <div role="status">
            <strong>What will change</strong>
            <ul className="changes">
              {expected.changes.map((change) => (
                <li key={change}>{change}</li>
              ))}
            </ul>
          </div>
        )}
      </Form>
    </Dialog>
  );
}
