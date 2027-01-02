// Adding a work item from anywhere in a project, by pressing C.

import { useState } from "react";
import { type FullItem, api } from "./api";
import { assignableTo, startChanges, startsIn } from "./choices";
import { useProject } from "./project";
import { navigate, withItem } from "./router";
import { Dialog, Field, Form, textFrom } from "./ui";

export function NewWork({ onClose }: { onClose: () => void }) {
  const { project, account, refresh } = useProject();
  const starts = startsIn(project);
  const [key, setKey] = useState(starts.find((start) => start.type === "task")?.key ?? starts[0]!.key);
  async function save(data: FormData) {
    const assignee = Number(data.get("assignee_id")) || null;
    const { key: itemKey } = await api<FullItem>("POST", `/projects/${project.id}/items`, {
      title: textFrom(data, "title"),
      ...(assignee && { assignee_id: assignee }),
      ...startChanges(starts.find((start) => start.key === key)!),
    });
    await refresh();
    onClose();
    navigate(withItem(itemKey));
  }
  return (
    <Dialog title="Add work" onClose={onClose}>
      <Form submit="Add" onSubmit={save} onCancel={onClose}>
        <Field label="Title">
          <input name="title" required maxLength={300} autoFocus />
        </Field>
        <div className="pair">
          <Field label="Type">
            <select value={key} onChange={(event) => setKey(event.target.value)}>
              {starts.map((start) => (
                <option key={start.key} value={start.key}>
                  {start.template ? `Template: ${start.name}` : start.name}
                </option>
              ))}
            </select>
          </Field>
          <Field label="Assignee">
            <select name="assignee_id">
              <option value="">Nobody yet</option>
              {assignableTo(project).map((member) => (
                <option key={member.id} value={member.id}>
                  {member.id === account.id ? `${member.name} (you)` : member.name}
                </option>
              ))}
            </select>
          </Field>
        </div>
      </Form>
    </Dialog>
  );
}
