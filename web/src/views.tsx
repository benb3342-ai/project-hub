// The menu of saved views: sets of filters kept under a name.

import { useState } from "react";
import { type SavedView, api } from "./api";
import { type Filters, activeRules, isSame } from "./filter-rules";
import { useProject } from "./project";
import { ConfirmButton, Dialog, Field, Form, Popover, textFrom } from "./ui";

export function ViewMenu() {
  const { project, account, isAdmin, canEdit, filters, setFilters, viewId, chooseView, attempt } = useProject();
  /** The view being named or edited, or "new" to save the current filters. */
  const [editing, setEditing] = useState<SavedView | "new" | null>(null);
  const current = project.views.find((view) => view.id === viewId);
  const isChanged = current !== undefined && !isSame(current.filters, filters);
  const hasFilters = Boolean(filters.text.trim() || filters.query?.trim()) || activeRules(filters).length > 0;
  const canChange = (view: SavedView) => view.user_id === account.id ? !view.is_shared || canEdit : isAdmin;

  const list = (title: string, views: SavedView[]) =>
    views.length > 0 && (
      <>
        <h3>{title}</h3>
        <ul className="menu" aria-label={title}>
          {views.map((view) => (
            <li key={view.id}>
              <button
                className="quiet"
                aria-current={view === current}
                title={view.user_id === account.id ? undefined : `Made by ${view.user_name}`}
                onClick={() => chooseView(view)}
              >
                {view.name}
              </button>
              {canChange(view) && (
                <button className="quiet" aria-label={`Edit ${view.name}`} onClick={() => setEditing(view)}>
                  Edit
                </button>
              )}
            </li>
          ))}
        </ul>
      </>
    );

  return (
    <>
      <Popover label={current ? `View: ${current.name}${isChanged ? " (changed)" : ""}` : "Views"} isActive={current !== undefined}>
        {(close) => (
          // Choosing anything finishes with the menu.
          <div className="view-menu" onClick={(event) => (event.target as Element).closest("button") && close()}>
            {project.views.length === 0 && <p className="muted">Choose some filters, then save them here to use again.</p>}
            {list("Yours", project.views.filter((view) => !view.is_shared))}
            {list("Shared with the project", project.views.filter((view) => view.is_shared))}
            <div className="buttons">
              {current && isChanged && canChange(current) && (
                <button onClick={() => attempt(() => api("PATCH", `/views/${current.id}`, { filters: tidy(filters) }))}>Update {current.name}</button>
              )}
              {current && isChanged && <button onClick={() => setFilters(current.filters)}>Undo changes</button>}
              <button disabled={!hasFilters} onClick={() => setEditing("new")}>
                Save as a new view
              </button>
            </div>
          </div>
        )}
      </Popover>
      {editing && <ViewForm view={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
    </>
  );
}

/** Leaves out anything that makes no difference to what is shown. */
const tidy = (filters: Filters): Filters => ({ text: filters.text.trim(), rules: activeRules(filters), query: filters.query?.trim() ?? "" });

function ViewForm({ view, onClose }: { view: SavedView | null; onClose: () => void }) {
  const { project, canEdit, filters, chooseView, refresh } = useProject();

  async function save(data: FormData) {
    const fields = { name: textFrom(data, "name"), is_shared: data.has("is_shared") };
    if (view) {
      await api("PATCH", `/views/${view.id}`, fields);
    } else {
      const saved = tidy(filters);
      const { id } = await api<{ id: number }>("POST", `/projects/${project.id}/views`, { ...fields, filters: saved });
      chooseView({ id, filters: saved });
    }
    await refresh();
    onClose();
  }

  return (
    <Dialog title={view ? "Edit view" : "Save view"} onClose={onClose}>
      <Form submit="Save" onCancel={onClose} onSubmit={save}>
        <Field label="Name">
          <input name="name" required maxLength={100} autoFocus defaultValue={view?.name} />
        </Field>
        {canEdit && (
          <label className="check">
            <input type="checkbox" name="is_shared" defaultChecked={view?.is_shared} />
            <span>Share with everyone in the project</span>
          </label>
        )}
      </Form>
      {view && (
        <ConfirmButton
          label="Delete view"
          question={`Delete ${view.name}${view.is_shared ? " for everyone" : ""}? No work items are changed.`}
          onConfirm={async () => {
            await api("DELETE", `/views/${view.id}`);
            await refresh();
            onClose();
          }}
        />
      )}
    </Dialog>
  );
}
