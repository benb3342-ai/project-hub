// Adds a milestone, or edits or deletes one. The timeline and the calendar both use it.

import { type Milestone, api } from "./api";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, textFrom } from "./ui";

export function MilestoneForm(props: { milestone: Milestone | null; onClose: () => void; onSaved: () => Promise<void> }) {
  const { milestone, onClose } = props;
  const { project, refresh } = useProject();
  return (
    <Dialog title={milestone ? "Edit milestone" : "Add milestone"} onClose={onClose}>
      <Form
        submit={milestone ? "Save" : "Add milestone"}
        onCancel={onClose}
        onSubmit={async (data) => {
          const fields = { name: textFrom(data, "name"), date: textFrom(data, "date"), is_reached: data.has("is_reached") };
          await (milestone
            ? api("PATCH", `/milestones/${milestone.id}`, fields)
            : api("POST", `/projects/${project.id}/milestones`, fields));
          // The project has its milestones too, and so does the work linked to them.
          await Promise.all([props.onSaved(), refresh()]);
          onClose();
        }}
      >
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={milestone?.name} />
        </Field>
        <Field label="Date">
          <input name="date" type="date" required defaultValue={milestone?.date} />
        </Field>
        <label className="check">
          <input name="is_reached" type="checkbox" defaultChecked={milestone?.is_reached} /> Reached
        </label>
      </Form>
      {milestone && (
        <ConfirmButton
          label="Delete milestone"
          question={`Delete ${milestone.name}? Work that is linked to it stays.`}
          onConfirm={async () => {
            await api("DELETE", `/milestones/${milestone.id}`);
            await Promise.all([props.onSaved(), refresh()]);
            onClose();
          }}
        />
      )}
    </Dialog>
  );
}
