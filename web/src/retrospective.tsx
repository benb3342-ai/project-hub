// A board for looking back at a sprint: what went well, what didn't, and actions that become work items.

import { type KeyboardEvent, useCallback, useEffect, useState } from "react";
import { type FullItem, type RetroCard, type RetroList, type Sprint, api, messageOf } from "./api";
import { assignableTo, sprintsFor, typeChanges, typesIn } from "./choices";
import { dragProps, useDropList } from "./drag";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { SprintChoice, sprintDates } from "./sprints";
import { Avatar, ConfirmButton, Dialog, Field, Form, Problem, textFrom } from "./ui";

const LISTS: { list: RetroList; title: string; hint: string }[] = [
  { list: "good", title: "What went well", hint: "Something to keep doing" },
  { list: "bad", title: "What didn't go well", hint: "Something that got in the way" },
  { list: "action", title: "Actions", hint: "Something to do about it" },
];
const MOST_TEXT = 1000;

type Attempt = (action: () => Promise<unknown>) => Promise<void>;

/** Saves on Enter, as in a chat. Shift and Enter starts a new line. */
function submitOnEnter(event: KeyboardEvent<HTMLTextAreaElement>) {
  if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
  event.preventDefault();
  event.currentTarget.form?.requestSubmit();
}

export function RetrospectiveScreen({ sprintId }: { sprintId: number | null }) {
  const { project } = useProject();
  // The one that is running, then the latest to finish.
  const sprints = project.sprints
    .filter((sprint) => sprint.status !== "planned")
    .sort((a, b) => a.status.localeCompare(b.status) || (b.end_date ?? "").localeCompare(a.end_date ?? "") || b.id - a.id);
  const sprint = sprints.find((option) => option.id === sprintId) ?? sprints[0];
  if (!sprint) return <p className="muted">The retrospective opens once a sprint starts.</p>;
  return (
    <section>
      <div className="toolbar">
        <SprintChoice sprints={sprints} chosen={sprint} screen="retrospective" />
        <span className="muted">{sprintDates(sprint)}</span>
      </div>
      <RetroBoard key={sprint.id} sprint={sprint} />
    </section>
  );
}

function RetroBoard({ sprint }: { sprint: Sprint }) {
  const { items, refresh } = useProject();
  const [cards, setCards] = useState<RetroCard[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [making, setMaking] = useState<RetroCard | null>(null);
  const reload = useCallback(async () => setCards(await api<RetroCard[]>("GET", `/sprints/${sprint.id}/retrospective`)), [sprint.id]);
  // `items` changes whenever the project reloads, which brings in what other people have added.
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload, items]);
  if (!cards) return <Problem message={problem} />;

  const attempt: Attempt = async (action) => {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await reload().catch(() => {});
  };

  function move(card: RetroCard, list: RetroList, beforeId: number | null) {
    const others = cards!.filter((other) => other.id !== card.id);
    const inList = others.filter((other) => other.list === list);
    const found = inList.findIndex((other) => other.id === beforeId);
    const position = found < 0 ? inList.length : found;
    // Shown in its new place straight away, and corrected by the reload if the server refused.
    setCards([...others.filter((other) => other.list !== list), ...inList.toSpliced(position, 0, { ...card, list })]);
    void attempt(() => api("PATCH", `/retro-cards/${card.id}`, { list, position }));
  }

  return (
    <>
      <Problem message={problem} />
      <div className="retro">
        {LISTS.map((column) => (
          <Column
            key={column.list}
            {...column}
            cards={cards.filter((card) => card.list === column.list)}
            attempt={attempt}
            onAdd={async (text) => {
              await api("POST", `/sprints/${sprint.id}/retrospective`, { list: column.list, text });
              await reload();
            }}
            onMove={(card, beforeId) => move(card, column.list, beforeId)}
            onMake={setMaking}
          />
        ))}
      </div>
      {making && (
        <MakeItem
          card={making}
          sprint={sprint}
          onClose={() => setMaking(null)}
          onMade={async () => {
            await refresh();
            await reload();
          }}
        />
      )}
    </>
  );
}

function Column(props: {
  title: string;
  hint: string;
  cards: RetroCard[];
  attempt: Attempt;
  onAdd: (text: string) => Promise<void>;
  onMove: (card: RetroCard, beforeId: number | null) => void;
  onMake: (card: RetroCard) => void;
}) {
  const { title, cards } = props;
  const { target, listProps } = useDropList(cards, props.onMove);
  return (
    <section aria-label={title}>
      <h2>
        {title} <span className="muted">{cards.length}</span>
      </h2>
      <ul className={`column ${target === null ? "drop-end" : ""}`} aria-label={title} {...listProps}>
        {cards.map((card) => (
          <Card key={card.id} card={card} isTarget={target === card.id} attempt={props.attempt} onMake={props.onMake} />
        ))}
      </ul>
      <Form className="retro-add" submit="Add" clearAfter onSubmit={(data) => props.onAdd(textFrom(data, "text"))}>
        <textarea name="text" rows={2} required maxLength={MOST_TEXT} aria-label={`Add to ${title}`} placeholder={props.hint} onKeyDown={submitOnEnter} />
      </Form>
    </section>
  );
}

/** `isTarget` is whether a card being dragged would land in front of this one. */
function Card({ card, isTarget, attempt, onMake }: { card: RetroCard; isTarget: boolean; attempt: Attempt; onMake: (card: RetroCard) => void }) {
  const { account, isAdmin } = useProject();
  const [editing, setEditing] = useState(false);
  const canChange = isAdmin || card.user_id === account.id;
  // While someone edits a card, dragging over its text should select the text.
  const listProps = { "data-item": card.id, className: isTarget ? "card drop-before" : "card", ...(!editing && { tabIndex: 0, "aria-describedby": "how-to-move" }), ...dragProps(card, !editing, card.text) };

  if (editing) {
    return (
      <li {...listProps}>
        <Form
          submit="Save"
          onCancel={() => setEditing(false)}
          onSubmit={async (data) => {
            await api("PATCH", `/retro-cards/${card.id}`, { text: textFrom(data, "text") });
            await attempt(async () => {});
            setEditing(false);
          }}
        >
          <textarea name="text" rows={3} required maxLength={MOST_TEXT} autoFocus aria-label="Change this card" defaultValue={card.text} onKeyDown={submitOnEnter} />
        </Form>
      </li>
    );
  }
  return (
    <li {...listProps}>
      <span className="card-text">{card.text}</span>
      {card.item_key && (
        <span>
          <span className={`dot ${card.category}`} />{" "}
          <Link href={withItem(card.item_key)}>
            {card.item_key}, {card.state_name}
          </Link>
        </span>
      )}
      {card.is_made && !card.item_key && <span className="muted">Its work item is now in another project.</span>}
      <div className="card-end">
        <Avatar name={card.user_name} />
        {card.list === "action" && !card.is_made && <button onClick={() => onMake(card)}>Create work item</button>}
        <span className="space" />
        {canChange && (
          <>
            <button className="quiet" aria-label={`Edit ${card.text}`} onClick={() => setEditing(true)}>
              Edit
            </button>
            <ConfirmButton label="Delete" question="Delete this card? This can't be undone." onConfirm={() => attempt(() => api("DELETE", `/retro-cards/${card.id}`))} />
          </>
        )}
      </div>
    </li>
  );
}

/** Turns an action into a work item. */
function MakeItem(props: { card: RetroCard; sprint: Sprint; onClose: () => void; onMade: () => Promise<void> }) {
  const { card, sprint } = props;
  const { project } = useProject();
  const types = typesIn(project);
  const firstLine = card.text.split("\n")[0]!.slice(0, 300);

  async function save(data: FormData) {
    const title = textFrom(data, "title");
    const type = types.find((option) => option.key === data.get("type"))!;
    // Keeps everything that was said when it doesn't all fit in the title.
    const said = card.text === title ? "" : `${card.text}\n\n`;
    await api<FullItem>("POST", `/retro-cards/${card.id}/item`, {
      title,
      ...typeChanges(type),
      description: `${said}From the retrospective for ${sprint.name}.`,
      assignee_id: Number(data.get("assignee_id")) || null,
      sprint_id: Number(data.get("sprint_id")) || null,
      team_id: sprint.team_id,
    });
    await props.onMade();
    props.onClose();
  }

  return (
    <Dialog title="Create a work item" onClose={props.onClose}>
      <Form submit="Create work item" onSubmit={save} onCancel={props.onClose}>
        <Field label="Title">
          <input name="title" required maxLength={300} autoFocus defaultValue={firstLine} />
        </Field>
        <Field label="Type">
          <select name="type" defaultValue="task">
            {types.map((type) => (
              <option key={type.key} value={type.key}>
                {type.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Person">
          <select name="assignee_id">
            <option value="">Unassigned</option>
            {assignableTo(project).map((person) => (
              <option key={person.id} value={person.id}>
                {person.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Sprint">
          <select name="sprint_id">
            <option value="">Backlog</option>
            {sprintsFor(project).map((option) => (
              <option key={option.id} value={option.id}>
                {option.name}
              </option>
            ))}
          </select>
        </Field>
      </Form>
    </Dialog>
  );
}
