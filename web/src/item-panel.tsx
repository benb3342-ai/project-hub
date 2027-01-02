// The panel that slides in beside a board or backlog to show one work item.

import { type ReactNode, useCallback, useEffect, useState } from "react";
import { QuickAdd } from "./backlog";
import { type FieldValue, type FullItem, type ItemChanges, type OwnField, type Named, type Priority, api, messageOf } from "./api";
import { type Start, assignableTo, fieldsFor, parentsFor, sprintsFor, startChanges, startsIn, typeChanges, typeOf, typesIn } from "./choices";
import { Definition } from "./cards";
import { Checklists } from "./checklists";
import { ItemComments } from "./comments";
import { type Command, useCommands } from "./commands";
import { Helpers } from "./helpers";
import { CopyItem, MoveItem } from "./copy-and-move";
import { FileList, attachTo } from "./files";
import { CreateBranch, GitLinks } from "./git";
import { FollowButton, FollowerNames, markRead } from "./inbox";
import { Links } from "./links";
import { Markdown, type PageSummary } from "./markdown";
import { ItemRisks } from "./risks";
import { ItemGoals } from "./goals";
import { milestonesFor, releasesFor } from "./milestones";
import { canMove } from "./moves";
import { Lock, VoteButton, WhoSees } from "./private";
import { ItemIcon, useProject } from "./project";
import { RepeatForm, describeRepetition } from "./repeats";
import { Link, navigate, withItem } from "./router";
import { TemplateForm } from "./templates";
import { TextBox } from "./text-box";
import { ConfirmButton, Form, PRIORITY_NAMES, Popover, Problem, addressOf, describe, formatDate, formatTime, linesIn, textFrom, today } from "./ui";
import { StopTimer, startTimer, useTimer } from "./timer";
import { detailsOf } from "./work-details";

/** Descriptions people were part-way through when they closed the panel, by work item. */
const drafts = new Map<number, Draft>();

interface Draft {
  text: string;
  /** What the description said when they started. */
  before: string;
}

export function ItemPanel({ itemKey, onClose }: { itemKey: string; onClose: () => void }) {
  const { project, items, account, canEdit, isAdmin, refresh } = useProject();
  const [item, setItem] = useState<FullItem | null>(null);
  const [skills, setSkills] = useState<Named[]>([]);
  const [pages, setPages] = useState<PageSummary[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [dialog, setDialog] = useState<"copy" | "move" | "template" | "repeat" | null>(null);

  const reload = useCallback(async () => {
    const latest = await api<FullItem>("GET", `/items/by-key/${encodeURIComponent(itemKey)}`);
    // An old link, or someone has just moved it to another project.
    if (latest.key !== itemKey) navigate(addressOf(latest.key), true);
    else setItem(latest);
  }, [itemKey]);
  const timer = useTimer();
  const [isStopping, setStopping] = useState(false);
  useEffect(() => {
    const recorded = () => void Promise.all([reload(), refresh()]).catch(() => {});
    window.addEventListener("time-recorded", recorded);
    return () => window.removeEventListener("time-recorded", recorded);
  }, [reload, refresh]);
  const updatedAt = items.find((other) => other.key === itemKey)?.updated_at;
  useEffect(() => {
    reload().catch((cause) => setProblem(messageOf(cause)));
  }, [reload, updatedAt]);
  const unreadId = item?.is_unread ? item.id : null;
  useEffect(() => {
    if (unreadId) void markRead({ item_id: unreadId }).catch(() => {});
  }, [unreadId]);
  useEffect(() => void api<Named[]>("GET", "/skills").then(setSkills, () => {}), []);
  // Needed to turn [[Page title]] into a link.
  useEffect(() => void api<PageSummary[]>("GET", `/projects/${project.id}/pages`).then(setPages, () => {}), [project.id]);

  useEffect(() => {
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !document.querySelector("dialog[open]")) onClose();
    };
    window.addEventListener("keydown", closeOnEscape);
    return () => window.removeEventListener("keydown", closeOnEscape);
  }, [onClose]);

  /** Does something to this work item, then reloads it and the lists behind it. */
  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await Promise.all([reload(), refresh()]).catch(() => {});
  }

  useCommands(item && canEdit ? commandsFor(item) : []);

  function commandsFor(open: FullItem): Command[] {
    const group = open.key;
    const set = (changes: ItemChanges) => () => void attempt(() => api("PATCH", `/items/${open.id}`, changes));
    const people = assignableTo(project, open).filter((member) => member.id !== open.assignee_id);
    return [
      ...people.filter((member) => member.id === account.id).map((me) => ({ name: "Assign to me", group, keys: "a", run: set({ assignee_id: me.id }) })),
      ...people
        .filter((member) => member.id === account.id)
        .map((me) =>
          open.helper_ids.includes(me.id)
            ? { name: "Stop helping with this", group, run: set({ helper_ids: open.helper_ids.filter((id) => id !== me.id) }) }
            : { name: "Help with this", group, run: set({ helper_ids: [...open.helper_ids, me.id] }) },
        ),
      ...project.states
        .filter((state) => state.id !== open.state_id && canMove(open.state_id, state, project, account.id))
        .map((state) => ({ name: `Move to ${state.name}`, group, run: set({ state_id: state.id }) })),
      ...people.filter((member) => member.id !== account.id).map((member) => ({ name: `Assign to ${member.name}`, group, isQuiet: true, run: set({ assignee_id: member.id }) })),
      ...(open.assignee_id === null ? [] : [{ name: "Assign to nobody", group, isQuiet: true, run: set({ assignee_id: null }) }]),
      ...(Object.entries(PRIORITY_NAMES) as [Priority, string][])
        .filter(([priority]) => priority !== open.priority)
        .map(([priority, name]) => ({ name: `Set priority to ${name}`, group, isQuiet: true, run: set({ priority }) })),
      ...([["copy", "Copy this"], ["move", "Move this to another project"], ["template", "Save this as a template"], ["repeat", "Make this repeat"]] as const)
        .filter(([what]) => !open.is_private || what === "copy" || what === "move")
        .map(([what, name]) => ({ name, group, isQuiet: true, run: () => setDialog(what) })),
    ];
  }

  if (!item) {
    return (
      <aside className="panel" aria-label="Work item">
        <button className="quiet close" onClick={onClose} aria-label="Close">
          ✕
        </button>
        <Problem message={problem} />
      </aside>
    );
  }

  const save = (changes: ItemChanges) => attempt(() => api("PATCH", `/items/${item.id}`, changes));

  const attach = (file: File) => attachTo(`/items/${item.id}`, file);
  async function attachPicture(file: File): Promise<number> {
    const id = await attach(file);
    void reload().catch(() => {});
    return id;
  }
  const isShown = (fileId: number) =>
    [item.description, ...item.comments.map((comment) => comment.body)].some((text) => text.includes(`/api/attachments/${fileId}/picture`));

  /** New work inside this starts in the same team and, unless it has finished, the same sprint. */
  const addChild = (title: string, start: Start) => {
    const sprint = project.sprints.find((other) => other.id === item.sprint_id && other.status !== "completed");
    return attempt(() =>
      api("POST", `/projects/${project.id}/items`, { title, ...startChanges(start), parent_id: item.id, team_id: item.team_id, sprint_id: sprint?.id ?? null }),
    );
  };

  const state = project.states.find((option) => option.id === item.state_id);
  const definition = linesIn(state?.definition_of_done ?? "");
  const children = items.filter((other) => other.parent_id === item.id);
  const types = typesIn(project);
  const type = typeOf(item, project);
  const childStarts = startsIn(project).filter((option) => option.level > type.level);
  const skill = skills.find((option) => option.id === item.skill_id);
  const assignable = assignableTo(project, item)
    // Point out who has the skill this work needs.
    .map((member) => (skill && member.skill_ids.includes(skill.id) ? { ...member, name: `${member.name} (${skill.name})` } : member));

  return (
    <aside className="panel" aria-label={`${item.key} ${item.title}`}>
      <header>
        <ItemIcon item={item} /> {item.is_private && <Lock />} <span className="key">{item.key}</span>
        <span className="space" />
        <VoteButton item={item} attempt={attempt} />
        <FollowButton path={`/items/${item.id}`} followers={item.followers} accountId={account.id} onChanged={reload} />
        {canEdit && (
          <Popover label="More">
            {(close) => (
              <div className="actions">
                {(
                  [
                    ["copy", "Copy"],
                    ["move", "Move to another project"],
                    // Everyone in the project can see templates and repeating work.
                    ...(item.is_private ? [] : ([["template", "Save as a template"], ["repeat", "Make this repeat"]] as const)),
                  ] as const
                ).map(([what, name]) => (
                  <button
                    key={what}
                    className="quiet"
                    onClick={() => {
                      close();
                      setDialog(what);
                    }}
                  >
                    {name}
                  </button>
                ))}
              </div>
            )}
          </Popover>
        )}
        {isAdmin && (
          <ConfirmButton
            label="Delete"
            question={`Delete ${item.key}, with its comments and files? It goes to the bin for 30 days.`}
            onConfirm={async () => {
              await api("DELETE", `/items/${item.id}`);
              onClose();
              await refresh();
            }}
          />
        )}
        <button className="quiet close" onClick={onClose} aria-label="Close">
          ✕
        </button>
      </header>
      <Problem message={problem} />
      {dialog === "copy" && <CopyItem item={item} onClose={() => setDialog(null)} />}
      {dialog === "move" && <MoveItem item={item} onClose={() => setDialog(null)} />}
      {dialog === "template" && <TemplateForm name="" details={{ ...detailsOf(item), title: "" }} onClose={() => setDialog(null)} />}
      {dialog === "repeat" && <RepeatForm details={detailsOf(item)} onClose={() => setDialog(null)} />}
      {item.repeat && (
        <p className="muted">
          Created by <Link href={`/p/${project.key}/settings`}>repeating work</Link>. {describeRepetition(item.repeat)}.
        </p>
      )}

      <fieldset disabled={!canEdit}>
        <SavedText key={item.title} label="Title" className="title-input" value={item.title} onSave={(title) => save({ title })} />
        <div className="properties">
          <Property label="Status">
            <Choice value={item.state_id} options={project.states} isOpen={(id) => canMove(item.state_id, project.states.find((other) => other.id === id)!, project, account.id)} onChoose={(id) => save({ state_id: id! })} />
          </Property>
          <Property label="Assignee">
            <Choice value={item.assignee_id} options={assignable} none="Unassigned" onChoose={(id) => save({ assignee_id: id })} />
          </Property>
          <Helpers item={item} people={assignable} canEdit={canEdit} onChange={(helper_ids) => void save({ helper_ids })} />
          <WhoSees item={item} save={(changes) => void save(changes)} />
          <Property label="Type">
            <select value={type.key} onChange={(event) => save(typeChanges(types.find((option) => option.key === event.target.value)!))}>
              {types.map((option) => (
                <option key={option.key} value={option.key}>
                  {option.name}
                </option>
              ))}
            </select>
          </Property>
          <Property label="Priority">
            <select value={item.priority} onChange={(event) => save({ priority: event.target.value as Priority })}>
              {Object.entries(PRIORITY_NAMES).map(([value, name]) => (
                <option key={value} value={value}>
                  {name}
                </option>
              ))}
            </select>
          </Property>
          <Property label="Sprint">
            <Choice value={item.sprint_id} options={sprintsFor(project, item)} none="Backlog" onChoose={(id) => save({ sprint_id: id })} />
          </Property>
          {(project.milestones.some((milestone) => !milestone.is_reached) || item.milestone_id !== null) && (
            <Property label="Milestone">
              <Choice
                value={item.milestone_id}
                options={milestonesFor(project.milestones, item)}
                none="None"
                onChoose={(id) => save({ milestone_id: id })}
              />
            </Property>
          )}
          {(releasesFor(project.releases, item).length > 0 || item.release_id !== null) && (
            <Property label="Release">
              <Choice value={item.release_id} options={releasesFor(project.releases, item)} none="None" onChoose={(id) => save({ release_id: id })} />
            </Property>
          )}
          {project.modules.length > 0 && (
            <Property label="Module">
              <Choice value={item.module_id} options={project.modules} none="None" onChoose={(id) => save({ module_id: id })} />
            </Property>
          )}
          {project.is_safe_on && item.type === "feature" && (
            <Property label="Planning Interval">
              <Choice value={item.interval_id} options={project.intervals} none="None" onChoose={(id) => save({ interval_id: id })} />
            </Property>
          )}
          {project.teams.length > 1 && (
            <Property label="Team">
              <Choice value={item.team_id} options={project.teams} onChoose={(id) => save({ team_id: id! })} />
            </Property>
          )}
          <Property label="Parent">
            <Choice
              value={item.parent_id}
              options={parentsFor(items, [item])}
              none="None"
              onChoose={(id) => save({ parent_id: id })}
            />
          </Property>
          <Property label="Points">
            <SavedNumber key={`points ${item.points}`} value={item.points} onSave={(points) => save({ points })} />
          </Property>
          <Property label="Hours">
            <SavedNumber key={`hours ${item.hours}`} value={item.hours} onSave={(hours) => save({ hours })} />
          </Property>
          <Property label="Skill needed">
            <Choice value={item.skill_id} options={skills} none="Any" onChoose={(id) => save({ skill_id: id })} />
          </Property>
          <Property label="Starts">
            <SavedDate key={`start ${item.start_date}`} value={item.start_date} onSave={(start_date) => save({ start_date })} />
          </Property>
          <Property label="Due">
            <SavedDate key={`due ${item.due_date}`} value={item.due_date} onSave={(due_date) => save({ due_date })} />
          </Property>
          {fieldsFor(item, project).map((field) => (
            <Property key={field.id} label={field.name}>
              <OwnValue field={field} value={item.field_values[field.id] ?? null} onSave={(value) => save({ field_values: { [field.id]: value } })} />
            </Property>
          ))}
        </div>
        {definition.length > 0 && (
          <div className="definition">
            <strong>Before this leaves {state?.name}</strong>
            <Definition lines={definition} />
          </div>
        )}
        {project.labels.length > 0 && (
          <div className="label-choices" role="group" aria-label="Labels">
            {project.labels.map((label) => {
              const on = item.label_ids.includes(label.id);
              const label_ids = on ? item.label_ids.filter((id) => id !== label.id) : [...item.label_ids, label.id];
              return (
                <button key={label.id} type="button" className="label" aria-pressed={on} onClick={() => save({ label_ids })}>
                  <span className="dot" style={{ background: label.colour }} /> {label.name}
                </button>
              );
            })}
          </div>
        )}
      </fieldset>

      <Description
        item={item}
        pages={pages}
        canEdit={canEdit}
        onAttach={attachPicture}
        onSave={async (description) => {
          await api("PATCH", `/items/${item.id}`, { description });
          await Promise.all([reload(), refresh()]);
        }}
      />

      <Checklists item={item} attempt={attempt} />

      {(children.length > 0 || (canEdit && childStarts.length > 0)) && (
        <>
          <h3>Contains</h3>
          <ul className="rows" aria-label="Contains">
            {children.map((child) => (
              <li key={child.id}>
                <Link className="row" href={withItem(child.key)}>
                  <ItemIcon item={child} />
                  <span className="key">{child.key}</span>
                  <span className="title">{child.title}</span>
                  <span className="tag">{project.states.find((state) => state.id === child.state_id)?.name}</span>
                </Link>
              </li>
            ))}
          </ul>
          {canEdit && childStarts.length > 0 && <QuickAdd key={type.key} section={item.key} starts={childStarts} onAdd={addChild} />}
        </>
      )}

      <Links item={item} attempt={attempt} />
      <ItemRisks risks={item.risks} />
      <ItemGoals item={item} canEdit={canEdit} attempt={attempt} />

      <div className="section-title">
        <h3>Time</h3>
        {timer?.item_id === item.id ? (
          <button onClick={() => setStopping(true)}>Stop timer</button>
        ) : (
          canEdit && (
            <button
              className="quiet"
              title={timer ? `This stops timing ${timer.key ?? "something else"}, and records it.` : undefined}
              onClick={() => attempt(() => startTimer(item.id))}
            >
              Start timer
            </button>
          )
        )}
      </div>
      {timer?.item_id === item.id && isStopping && <StopTimer running={timer} onClose={() => setStopping(false)} />}
      <p>
        {item.hours_spent} {item.hours_spent === 1 ? "hour" : "hours"} recorded
        {item.hours !== null && ` of ${item.hours} estimated`}
      </p>
      <ul className="files">
        {item.time.map((entry) => (
          <li key={entry.id}>
            <span>
              {entry.hours} h{entry.is_overtime && " of overtime"}, {entry.user_name}, {formatDate(entry.day)}
              {entry.note && <span className="muted"> {entry.note}</span>}
            </span>
            {canEdit && (isAdmin || entry.user_id === account.id) && (
              <ConfirmButton
                label="Delete time"
                question={`Delete these ${entry.hours} hours? This can't be undone.`}
                onConfirm={() => attempt(() => api("DELETE", `/time/${entry.id}`))}
              />
            )}
          </li>
        ))}
      </ul>
      {canEdit && (
        <Form
          className="inline-form time-form"
          submit="Record time"
          clearAfter
          onSubmit={async (data) => {
            await api("POST", `/items/${item.id}/time`, {
              day: textFrom(data, "day"),
              hours: Number(data.get("hours")),
              note: textFrom(data, "note"),
              is_overtime: data.has("is_overtime"),
            });
            await Promise.all([reload(), refresh()]);
          }}
        >
          <input name="hours" type="number" min="0.01" max="24" step="any" required aria-label="Hours worked" placeholder="Hours" />
          <input name="day" type="date" required aria-label="Day worked" defaultValue={today()} />
          <input name="note" maxLength={500} aria-label="Note about the time" placeholder="Note (optional)" />
          <label>
            <input name="is_overtime" type="checkbox" /> Overtime
          </label>
        </Form>
      )}

      {item.pages.length > 0 && (
        <>
          <h3>Wiki pages that mention this</h3>
          <ul className="files">
            {item.pages.map((page) => (
              <li key={page.id}>
                <Link href={`/p/${page.project_key}/wiki/${page.id}`}>{page.title}</Link>
              </li>
            ))}
          </ul>
        </>
      )}

      <GitLinks links={item.git} />
      {canEdit && <CreateBranch item={item} onCreated={reload} />}

      <h3>Files</h3>
      <FileList
        files={item.attachments}
        warningFor={(file) => (isShown(file.id) ? "It is shown in the description or a comment, and will be missing there." : "")}
        onDelete={(file) => attempt(() => api("DELETE", `/attachments/${file.id}`))}
      />
      {canEdit && (
        <label className="file-button">
          Attach files
          <input
            type="file"
            multiple
            onChange={(event) => {
              const files = [...(event.target.files ?? [])];
              event.target.value = "";
              void attempt(async () => {
                for (const file of files) await attach(file);
              });
            }}
          />
        </label>
      )}

      <h3>Comments</h3>
      <ItemComments item={item} pages={pages} onAttach={attachPicture} onChanged={reload} />
      <FollowerNames followers={item.followers} />

      <h3>History</h3>
      <ul className="activity">
        {item.activity.map((entry) => (
          <li key={entry.id}>
            <strong>{entry.user_name}</strong> {describe(entry)} <time className="muted">{formatTime(entry.created_at)}</time>
          </li>
        ))}
      </ul>
    </aside>
  );
}

function Description(props: {
  item: FullItem;
  pages: PageSummary[];
  canEdit: boolean;
  onAttach: (file: File) => Promise<number>;
  onSave: (description: string) => Promise<void>;
}) {
  const { item } = props;
  const [draft, setDraft] = useState<Draft | null>(props.canEdit ? (drafts.get(item.id) ?? null) : null);

  function keep(next: Draft | null) {
    setDraft(next);
    if (next && next.text !== next.before) drafts.set(item.id, next);
    else drafts.delete(item.id);
  }

  async function save() {
    if (item.description !== draft!.before) {
      keep({ ...draft!, before: item.description });
      throw new Error("Someone else changed this while you were writing. Save again to replace their version, or cancel to see it.");
    }
    await props.onSave(draft!.text);
    keep(null);
  }

  return (
    <>
      <div className="section-title">
        <h3>Description</h3>
        {props.canEdit && !draft && (
          <button className="quiet" aria-label="Edit description" onClick={() => keep({ text: item.description, before: item.description })}>
            {item.description ? "Edit" : "Add"}
          </button>
        )}
      </div>
      {draft ? (
        <Form submit="Save" onCancel={() => keep(null)} onSubmit={save}>
          <TextBox
            autoFocus
            aria-label="Description"
            placeholder="Add more detail"
            rows={Math.min(20, Math.max(6, draft.text.split("\n").length + 1))}
            value={draft.text}
            onChange={(event) => keep({ ...draft, text: event.target.value })}
            onAttach={props.onAttach}
          />
        </Form>
      ) : item.description ? (
        <Markdown text={item.description} pages={props.pages} />
      ) : (
        <p className="muted">No description</p>
      )}
    </>
  );
}

function Property({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="property">
      <span>{label}</span>
      {children}
    </label>
  );
}

function Choice(props: { value: number | null; options: Named[]; none?: string; isOpen?: (id: number) => boolean; onChoose: (id: number | null) => void }) {
  return (
    <select value={props.value ?? ""} onChange={(event) => props.onChoose(event.target.value ? Number(event.target.value) : null)}>
      {props.none && <option value="">{props.none}</option>}
      {props.options.map((option) => (
        <option key={option.id} value={option.id} disabled={props.isOpen && !props.isOpen(option.id)}>
          {option.name}
        </option>
      ))}
    </select>
  );
}

/** The control for one of the project's own fields. */
function OwnValue(props: { field: OwnField; value: FieldValue | null; onSave: (value: FieldValue | boolean | null) => void }) {
  const { field, value, onSave } = props;
  switch (field.kind) {
    case "text":
      return <SavedText key={value} value={String(value ?? "")} maxLength={500} onSave={onSave} />;
    case "number":
      return <SavedNumber key={value} value={value as number | null} canBeNegative onSave={onSave} />;
    case "date":
      return <SavedDate key={value} value={value as string | null} onSave={onSave} />;
    case "choice":
      return <Choice value={value as number | null} options={field.options} none="None" onChoose={onSave} />;
    case "checkbox":
      return <input type="checkbox" checked={value !== null} onChange={(event) => onSave(event.target.checked)} />;
  }
}

// These inputs save when someone moves on from them, rather than on every key press.
// Their `key` includes the saved value, so they start afresh when it changes.

function SavedText(props: {
  /** Leave out when a label is already around it. */
  label?: string;
  value: string;
  onSave: (value: string) => void;
  className?: string;
  maxLength?: number;
}) {
  const [text, setText] = useState(props.value);
  return (
    <input
      aria-label={props.label}
      className={props.className}
      maxLength={props.maxLength ?? 300}
      value={text}
      onChange={(event) => setText(event.target.value)}
      onBlur={() => {
        if (text !== props.value) props.onSave(text);
      }}
    />
  );
}

function SavedNumber({ value, canBeNegative, onSave }: { value: number | null; canBeNegative?: boolean; onSave: (value: number | null) => void }) {
  const [text, setText] = useState(value === null ? "" : String(value));
  return (
    <input
      type="number"
      min={canBeNegative ? undefined : 0}
      step="any"
      value={text}
      onChange={(event) => setText(event.target.value)}
      onBlur={(event) => {
        // A half-typed number reads as empty, which mustn't wipe what was there.
        if (event.target.validity.badInput) return;
        const next = text === "" ? null : Number(text);
        if (next !== value) onSave(next);
      }}
    />
  );
}

function SavedDate({ value, onSave }: { value: string | null; onSave: (value: string | null) => void }) {
  const [text, setText] = useState(value ?? "");
  return (
    <input
      type="date"
      value={text}
      onChange={(event) => setText(event.target.value)}
      onBlur={() => {
        if (text !== (value ?? "")) onSave(text || null);
      }}
    />
  );
}
