// Small pieces shared by several screens.

import { type FormEvent, type ReactNode, useEffect, useRef, useState } from "react";
import { type Activity, type Priority, api, messageOf } from "./api";

export const PRIORITY_NAMES: Record<Priority, string> = {
  urgent: "Urgent",
  high: "High",
  medium: "Medium",
  low: "Low",
  none: "No priority",
};

/** Three bars, filled to show how pressing something is. */
export function PriorityIcon({ priority }: { priority: Priority }) {
  if (priority === "none") return null;
  const filled = { urgent: 3, high: 3, medium: 2, low: 1 }[priority];
  return (
    <svg className={`priority-icon ${priority}`} viewBox="0 0 16 16" role="img" aria-label={`${PRIORITY_NAMES[priority]} priority`}>
      <title>{`${PRIORITY_NAMES[priority]} priority`}</title>
      {[0, 1, 2].map((bar) => (
        <rect key={bar} x={2 + bar * 4.5} y={10 - bar * 4} width="3" height={4 + bar * 4} rx="1" opacity={bar < filled ? 1 : 0.25} />
      ))}
    </svg>
  );
}

export function Avatar({ name }: { name: string }) {
  const words = name.trim().split(/\s+/);
  const initials = (words[0]?.[0] ?? "") + (words.length > 1 ? (words.at(-1)?.[0] ?? "") : "");
  return (
    <span className="avatar" title={name} role="img" aria-label={name}>
      {initials.toUpperCase()}
    </span>
  );
}

export function Problem({ message }: { message: string | null }) {
  return message ? (
    <p className="problem" role="alert">
      {message}
    </p>
  ) : null;
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}

/** A form that shows what went wrong and can't be sent twice at once. */
export function Form(props: {
  onSubmit: (data: FormData) => Promise<unknown>;
  submit: string;
  onCancel?: () => void;
  /** What the button that leaves says, if "Cancel" would be wrong. */
  cancel?: string;
  /** Empty the form after it succeeds, ready for another entry. */
  clearAfter?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    setBusy(true);
    setProblem(null);
    try {
      await props.onSubmit(new FormData(form));
      if (props.clearAfter) form.reset();
    } catch (cause) {
      setProblem(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  return (
    <form className={props.className ?? "form"} onSubmit={send}>
      {props.children}
      <Problem message={problem} />
      <div className="buttons">
        <button className="primary" disabled={busy}>
          {props.submit}
        </button>
        {props.onCancel && (
          <button type="button" onClick={props.onCancel}>
            {props.cancel ?? "Cancel"}
          </button>
        )}
      </div>
    </form>
  );
}

/** A number and a word that takes an "s", such as "3 days". */
export const count = (number: number, word: string) => `${Math.round(number * 10) / 10} ${word}${number === 1 ? "" : "s"}`;

/** The lines of some text, without blank ones. */
export const linesIn = (text: string) =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

export const textFrom = (data: FormData, name: string) => String(data.get(name) ?? "");

export function Dialog({ title, className, onClose, children }: { title: string; className?: string; onClose: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  return (
    <dialog ref={dialog} className={className} onClose={onClose} aria-label={title}>
      <h2>{title}</h2>
      {children}
    </dialog>
  );
}

/** Lines a panel up with the right of its button when it would go off the edge. */
function keepOnScreen(panel: HTMLElement | null) {
  if (panel && panel.getBoundingClientRect().right > window.innerWidth) panel.style.right = "0";
}

/** A button that opens a small panel beneath it, until Escape is pressed or something else is clicked. */
export function Popover(props: {
  label: ReactNode;
  /** Picks the button out, for a choice that is in use. */
  isActive?: boolean;
  startOpen?: boolean;
  onClose?: () => void;
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(props.startOpen ?? false);
  const box = useRef<HTMLDivElement>(null);
  const close = () => {
    setOpen(false);
    props.onClose?.();
  };
  const latestClose = useRef(close);
  latestClose.current = close;

  useEffect(() => {
    if (!open) return;
    const closeOutside = (event: Event) => {
      if (!box.current?.contains(event.target as Node)) latestClose.current();
    };
    // Nothing has the focus after pressing a button that is then switched off, so Escape wouldn't reach the box below.
    const closeOnEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || document.activeElement !== document.body) return;
      event.stopPropagation();
      latestClose.current();
    };
    document.addEventListener("keydown", closeOnEscape);
    document.addEventListener("pointerdown", closeOutside);
    document.addEventListener("focusin", closeOutside);
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
      document.removeEventListener("pointerdown", closeOutside);
      document.removeEventListener("focusin", closeOutside);
    };
  }, [open]);

  return (
    <div
      className="popover"
      ref={box}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || !open) return;
        // Escape should close this, not a work item that is open beside it.
        event.stopPropagation();
        close();
        box.current?.querySelector("button")?.focus();
      }}
    >
      <button type="button" className={props.isActive ? "in-use" : ""} aria-expanded={open} onClick={() => (open ? close() : setOpen(true))}>
        <span>{props.label}</span> <span aria-hidden="true">▾</span>
      </button>
      {open && (
        <div className="popover-panel" ref={keepOnScreen}>
          {props.children(close)}
        </div>
      )}
    </div>
  );
}

/** A name that saves when someone finishes editing it. */
export function Rename(props: { what: string; value: string; onSave: (name: string) => void; className?: string; maxLength?: number }) {
  return (
    <input
      key={props.value}
      className={props.className}
      aria-label={props.what}
      defaultValue={props.value}
      maxLength={props.maxLength ?? 50}
      onBlur={(event) => {
        const name = event.target.value.trim();
        if (!name) event.target.value = props.value;
        else if (name !== props.value) props.onSave(name);
      }}
    />
  );
}

/** Asks before deleting something, or anything else that is hard to undo. */
export function ConfirmButton(props: { label: string; question: string; onConfirm: () => Promise<unknown>; /** For something that can be put right, unlike deleting. */ isSafe?: boolean }) {
  const [asking, setAsking] = useState(false);
  return (
    <>
      <button type="button" className={props.isSafe ? "primary" : "danger"} onClick={() => setAsking(true)}>
        {props.label}
      </button>
      {asking && (
        <Dialog title={props.label} onClose={() => setAsking(false)}>
          <Form
            submit={props.label}
            onCancel={() => setAsking(false)}
            onSubmit={async () => {
              await props.onConfirm();
              setAsking(false);
            }}
          >
            <p>{props.question}</p>
          </Form>
        </Dialog>
      )}
    </>
  );
}

const DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
const SHORT_DATE = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", timeZone: "UTC" });
const DATE_TIME = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });

export const formatDate = (day: string) => DATE.format(new Date(day));
export const formatShortDate = (day: string) => SHORT_DATE.format(new Date(day));
export const formatTime = (time: string) => DATE_TIME.format(new Date(time));

/** The day a moment falls on where the person is, in the form 2027-01-31. */
export const localDay = (time: Date) => new Date(time.getTime() - time.getTimezoneOffset() * 60_000).toISOString().slice(0, 10);

export const today = () => localDay(new Date());

/** The address that opens a work item from outside its project. */
export const addressOf = (key: string) => `/p/${key.split("-")[0]}/board?item=${key}`;

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export interface InstallationSettings {
  currency: string;
  currencies: string[];
  version: string;
}

/** Returns a function that writes an amount, given in hundredths, in this installation's currency. */
export function useMoney(): (amount: number) => string {
  const [currency, setCurrency] = useState<string | null>(null);
  useEffect(() => void api<InstallationSettings>("GET", "/settings").then((settings) => setCurrency(settings.currency), () => {}), []);
  if (!currency) return () => "";
  const format = new Intl.NumberFormat("en-GB", { style: "currency", currency });
  return (amount) => format.format(amount / 100);
}

const FIELD_NAMES: Record<string, string> = {
  state_id: "status",
  team_id: "team",
  sprint_id: "sprint",
  parent_id: "parent",
  assignee_id: "assignee",
  skill_id: "skill",
  interval_id: "Planning Interval",
  milestone_id: "milestone",
  release_id: "release",
  module_id: "module",
  business_value: "business value",
  time_criticality: "time criticality",
  risk_reduction: "risk reduction",
  job_size: "job size",
  start_date: "start date",
  due_date: "due date",
};

/** How the history words each kind of link, before the name of the other work item. */
const LINK_WORDS: Record<string, string> = {
  relates_to: "relates to",
  duplicates: "duplicates",
  duplicated_by: "is duplicated by",
  caused_by: "was caused by",
  causes: "caused",
};

/** What the history calls each list of things to tick off. */
const LIST_WORDS: Record<string, string> = { checklist: "checklist", criteria: "acceptance criteria" };

const IS_DAY = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/;

/** Describes one change in words, to follow the person's name. */
export function describe({ field, old_value, new_value }: Pick<Activity, "field" | "old_value" | "new_value">): string {
  // A project's own fields are kept as "field:" and their name.
  const isOwn = field.startsWith("field:");
  const name = isOwn ? field.slice("field:".length) : (FIELD_NAMES[field] ?? field);
  const isDate = field === "start_date" || field === "due_date" || (isOwn && [old_value, new_value].every((value) => !value || IS_DAY.test(value)));
  const [before, after] = [old_value, new_value].map((value) => (isDate && value ? formatDate(value) : value));
  const [list = "", isTicked] = field.split("_");
  if (LIST_WORDS[list]) {
    if (isTicked) return after ? `ticked off “${after}”` : `unticked “${before}”`;
    if (before == null) return `added ${after?.split("\n").map((line) => `“${line}”`).join(", ")} to the ${LIST_WORDS[list]}`;
    return after == null ? `removed “${before}” from the ${LIST_WORDS[list]}` : `changed “${before}” to “${after}” in the ${LIST_WORDS[list]}`;
  }
  if (field === "project") return `moved this from ${before} to ${after}`;
  if (field === "created") return after ? `copied this from ${after}` : "created this";
  if (field === "restored") return "restored this from the bin";
  if (field === "is_private") return after === "yes" ? "made this private" : "let everyone in the project see this";
  if (field === "readers") return after ? `shared this with ${after}` : "stopped sharing this with anyone else";
  if (field === "description") return "edited the description";
  if (field === "attachment") return after ? `attached ${after}` : `deleted the file ${before}`;
  if (field === "waits_for") return after ? `made this wait for ${after}` : `stopped this waiting for ${before}`;
  if (LINK_WORDS[field]) return after ? `said this ${LINK_WORDS[field]} ${after}` : `removed the link that said this ${LINK_WORDS[field]} ${before}`;
  if (after == null) return `removed the ${name} (was ${before})`;
  if (before == null) return `set the ${name} to ${after}`;
  return `changed the ${name} from ${before} to ${after}`;
}
