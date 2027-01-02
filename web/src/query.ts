// The search language: one line of text that says exactly which work to show, such as
//
//   person = me and (due < friday or priority >= high) and status != done
//
// This file reads that text. typed-search.tsx draws the box it is typed in.

import type { Item, OwnField } from "./api";
import { type FilterField, type Option, type Surroundings, fieldName, filterFields, isDateField, itemFilter, optionsFor } from "./filter-rules";
import { PRIORITY_NAMES, localDay } from "./ui";

type Test = (item: Item) => boolean;

/** How a field is compared: with a date, a number, some words, or a name from a list. */
type Kind = "date" | "number" | "text" | "list";

interface SearchField {
  name: string;
  kind: Kind;
  /** What to compare. Lists use the filters' own rules instead. */
  read?: (item: Item) => string | number | null;
  filter?: FilterField;
}

/** Things that are true or not, used as "is blocked" or "is not blocked". */
const FACTS: Record<string, (item: Item, around: Surroundings) => boolean> = {
  blocked: (item) => item.is_blocked,
  private: (item) => item.is_private,
  overdue: (item, around) => itemFilter({ text: "", rules: [{ field: "due_date", is_not: false, values: ["overdue"] }] }, around)(item),
  finished: (item, { project }) => ["done", "cancelled"].includes(project.states.find((state) => state.id === item.state_id)?.category ?? ""),
};

const DAYS = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const DATE_WORDS = ["today", "tomorrow", "yesterday", ...DAYS.slice(1, 6), "+7d", "-7d"];

/** Everything that can be searched by in a project, by the name people see. */
export function searchFields({ project }: Pick<Surroundings, "project">): SearchField[] {
  const own = (field: OwnField): SearchField | null =>
    field.kind === "text" || field.kind === "number"
      ? { name: field.name, kind: field.kind, read: (item) => (item.field_values[field.id] as string | number | undefined) ?? null }
      : null;
  const filters = filterFields(project).map((field): SearchField => {
    const mine = project.fields.find((other) => field === `field:${other.id}`);
    const typed = mine && own(mine);
    if (typed) return typed;
    const name = fieldName(field, project);
    if (!isDateField(field, project)) return { name, kind: "list", filter: field };
    if (mine) return { name, kind: "date", read: (item) => (item.field_values[mine.id] as string | undefined) ?? null };
    if (field === "created_at" || field === "updated_at") return { name, kind: "date", read: (item) => localDay(new Date(item[field])) };
    return { name, kind: "date", read: (item) => item[field as "start_date" | "due_date"] };
  });
  return [
    ...filters,
    { name: "Title", kind: "text", read: (item) => item.title },
    { name: "Number", kind: "text", read: (item) => item.key },
    { name: "Points", kind: "number", read: (item) => item.points },
    { name: "Hours", kind: "number", read: (item) => item.hours },
    { name: "Hours recorded", kind: "number", read: (item) => item.hours_spent },
    { name: "Votes", kind: "number", read: (item) => item.votes },
  ];
}

/** Other words people are likely to try for the same thing. */
const ALSO_CALLED: Record<string, string> = { assignee: "person", labels: "label", key: "number", start: "starts", "due date": "due", points: "points" };

/** Reads a date such as 2027-01-31, 31/1/2027, tomorrow, friday, +3d or -2w. A day of the week is the next one, or today. */
export function readDay(text: string, now = new Date()): string | null {
  const words = text.trim().toLowerCase();
  const day = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const later = (days: number) => {
    day.setDate(day.getDate() + days);
    return localDay(day);
  };
  const exact = (year: string, month: string, date: string) => {
    const found = new Date(Number(year), Number(month) - 1, Number(date));
    return found.getMonth() === Number(month) - 1 ? localDay(found) : null;
  };
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(words);
  if (iso) return exact(iso[1]!, iso[2]!, iso[3]!);
  const british = /^(\d{1,2})\/(\d{1,2})\/(\d{4})$/.exec(words);
  if (british) return exact(british[3]!, british[2]!, british[1]!);
  const steps = /^([+-]\d{1,4})([dw])$/.exec(words);
  if (steps) return later(Number(steps[1]) * (steps[2] === "w" ? 7 : 1));
  if (words === "today") return later(0);
  if (words === "tomorrow") return later(1);
  if (words === "yesterday") return later(-1);
  const weekday = DAYS.indexOf(words);
  return weekday < 0 ? null : later((weekday - day.getDay() + 7) % 7);
}

/** Says what is wrong with a search, and where. */
class Mistake extends Error {
  constructor(
    message: string,
    readonly at: number,
  ) {
    super(message);
  }
}

const OPERATORS = ["!=", "<=", ">=", "=", "<", ">", "~"] as const;
type Operator = (typeof OPERATORS)[number];

const quoted = (text: string) => (/^[\w./+-]+( [\w./+-]+)*$/.test(text) && !/\b(and|or|not|in)\b/i.test(text) ? text : `"${text}"`);

class Reader {
  private place = 0;
  private readonly fields: SearchField[];
  /** What could come next at the end of the text, to suggest. */
  expected: { from: number; words: string[] } = { from: 0, words: [] };

  constructor(
    private readonly text: string,
    private readonly around: Surroundings,
  ) {
    this.fields = searchFields(around);
  }

  whole(): Test {
    const test = this.either();
    this.skipSpace();
    if (this.place < this.text.length) {
      this.expect(["and", "or"]);
      throw new Mistake(`Join conditions with "and" or "or" before "${this.rest().split(" ")[0]}".`, this.place);
    }
    this.expect(["and", "or"]);
    return test;
  }

  private rest = () => this.text.slice(this.place);

  private skipSpace() {
    while (/\s/.test(this.text[this.place] ?? "")) this.place += 1;
  }

  private expect(words: string[]) {
    this.expected = { from: this.place, words };
  }

  /** Steps over a word or sign if it is next. */
  private take(word: string): boolean {
    this.skipSpace();
    const isWord = /\w$/.test(word);
    if (!this.rest().toLowerCase().startsWith(word) || (isWord && /^\w/.test(this.rest().slice(word.length)))) return false;
    this.place += word.length;
    return true;
  }

  private either(): Test {
    const tests = [this.both()];
    while (this.take("or")) tests.push(this.both());
    return (item) => tests.some((test) => test(item));
  }

  private both(): Test {
    const tests = [this.one()];
    while (this.take("and")) tests.push(this.one());
    return (item) => tests.every((test) => test(item));
  }

  private one(): Test {
    if (this.take("not")) {
      const test = this.one();
      return (item) => !test(item);
    }
    if (this.take("(")) {
      const test = this.either();
      if (!this.take(")")) throw new Mistake('There is a "(" without a ")" to match.', this.place);
      return test;
    }
    return this.condition();
  }

  private condition(): Test {
    this.skipSpace();
    this.expect([...this.fields.map((field) => field.name), "is", "not"]);
    const start = this.place;
    if (this.take("is")) {
      const isNot = this.take("not");
      this.skipSpace();
      this.expect([...Object.keys(FACTS), ...(isNot ? [] : ["not"])]);
      const fact = Object.keys(FACTS).find((name) => this.take(name));
      if (!fact) throw new Mistake(`After "is", use one of: ${Object.keys(FACTS).join(", ")}.`, this.place);
      return (item) => FACTS[fact]!(item, this.around) !== isNot;
    }
    const field = this.field();
    if (!field) {
      if (!this.rest()) throw new Mistake("Something is missing at the end.", start);
      const [word] = /^\S+/.exec(this.rest())!;
      throw new Mistake(`There is nothing called "${word}" to search by.`, start);
    }
    this.skipSpace();
    this.expect([...this.operatorsFor(field), "in", "is empty", "is not empty"]);
    if (this.take("is")) {
      const isNot = this.take("not");
      if (!this.take("empty")) throw new Mistake(`After "${field.name} is", write "empty" or "not empty".`, this.place);
      const isEmpty = this.emptiness(field);
      return (item) => isEmpty(item) !== isNot;
    }
    const isNot = this.take("not");
    if (this.take("in")) {
      const tests = this.list(field);
      return (item) => tests.some((test) => test(item)) !== isNot;
    }
    const operator = isNot ? undefined : OPERATORS.find((sign) => this.take(sign));
    if (!operator) throw new Mistake(`After "${field.name}", use ${this.operatorsFor(field).join(" ")} or "in".`, this.place);
    if (!this.operatorsFor(field).includes(operator)) {
      throw new Mistake(`${field.name} can't be compared with ${operator}. Use ${this.operatorsFor(field).join(" ")} or "in".`, this.place);
    }
    return this.compare(field, operator);
  }

  /** The longest name that fits, as some fields have several words in theirs. */
  private field(): SearchField | undefined {
    const byLength = this.fields.toSorted((a, b) => b.name.length - a.name.length);
    for (const field of byLength) if (this.take(field.name.toLowerCase())) return field;
    for (const [word, name] of Object.entries(ALSO_CALLED)) {
      if (this.take(word)) return this.fields.find((field) => field.name.toLowerCase() === name);
    }
    return undefined;
  }

  private operatorsFor({ kind, filter }: SearchField): Operator[] {
    if (kind === "text") return ["=", "!=", "~"];
    if (kind === "list" && filter !== "priority") return ["=", "!="];
    return ["=", "!=", "<", "<=", ">", ">="];
  }

  private list(field: SearchField): Test[] {
    if (!this.take("(")) throw new Mistake('Put what comes after "in" in brackets, with commas between.', this.place);
    const tests = [this.compare(field, "=")];
    while (this.take(",")) tests.push(this.compare(field, "="));
    if (!this.take(")")) throw new Mistake('There is a "(" without a ")" to match.', this.place);
    return tests;
  }

  /** Reads what a field is compared with: some words in quotes, or everything up to the next "and", "or", comma or bracket. */
  private value(field: SearchField): string {
    this.skipSpace();
    this.expect(this.valuesFor(field));
    const start = this.place;
    const quote = this.text[this.place];
    if (quote === '"' || quote === "'") {
      const end = this.text.indexOf(quote, this.place + 1);
      if (end < 0) throw new Mistake("There is a quotation mark without another to match.", start);
      this.place = end + 1;
      return this.text.slice(start + 1, end);
    }
    // Numbers and dates are one word. Names can be several.
    const isOneWord = field.kind === "number" || field.kind === "date";
    const [found = ""] = (isOneWord ? /^[^\s,()]*/ : /^.*?(?=\s+(?:and|or)\b|[,()]|$)/i).exec(this.rest()) ?? [];
    if (!found.trim()) throw new Mistake(`Say what ${field.name} should be.`, start);
    this.place += found.length;
    return found.trim();
  }

  private valuesFor({ kind, filter }: SearchField): string[] {
    if (kind === "date") return DATE_WORDS;
    if (!filter) return [];
    return optionsFor(filter, this.around)
      .filter((option) => option.value !== "none")
      .map((option) => quoted(this.shortName(option, filter)));
  }

  /** Parents go by their number, so that a new title doesn't matter. */
  private shortName = (option: Option, filter: FilterField) => (filter === "parent" ? option.name.split(" ")[0]! : option.name);

  private emptiness(field: SearchField): Test {
    const { read, filter } = field;
    if (read) return (item) => read(item) === null || read(item) === "";
    if (!optionsFor(filter!, this.around).some((option) => option.value === "none")) return () => false;
    return itemFilter({ text: "", rules: [{ field: filter!, is_not: false, values: ["none"] }] }, this.around);
  }

  private compare(field: SearchField, operator: Operator): Test {
    const start = this.place;
    const wanted = this.value(field);
    const { kind, read, filter } = field;
    if (kind === "list") return this.compareWithList(filter!, field.name, operator, wanted, start);
    if (kind === "text") {
      const words = wanted.toLowerCase();
      const found = (item: Item) => String(read!(item) ?? "").toLowerCase();
      if (operator === "~") return (item) => found(item).includes(words);
      return (item) => (found(item) === words) === (operator === "=");
    }
    const value = kind === "date" ? readDay(wanted) : Number(wanted);
    if (value === null) throw new Mistake(`"${wanted}" isn't a date. Try friday, +7d or 2027-01-31.`, start);
    if (Number.isNaN(value)) throw new Mistake(`"${wanted}" isn't a number.`, start);
    return (item) => holds(read!(item), operator, value);
  }

  private compareWithList(filter: FilterField, name: string, operator: Operator, wanted: string, start: number): Test {
    const words = wanted.toLowerCase();
    const options = optionsFor(filter, this.around);
    const called = (option: Option) => this.shortName(option, filter).toLowerCase();
    const exact = options.find((option) => called(option) === words || option.name.toLowerCase() === words);
    // "Grace" is enough for Grace Hopper, when there is only one.
    const close = options.filter((option) => called(option).startsWith(words));
    const option = exact ?? (close.length === 1 ? close[0] : undefined);
    if (!option) {
      const what = close.length > 1 ? `more than one thing called "${wanted}"` : `no "${wanted}"`;
      const some = (close.length > 1 ? close : options).slice(0, 8).map((other) => this.shortName(other, filter));
      throw new Mistake(`There is ${what} under ${name}.${some.length > 0 ? ` You could use: ${some.join(", ")}.` : ""}`, start);
    }
    if (filter === "priority" && operator !== "=" && operator !== "!=") {
      const order = Object.keys(PRIORITY_NAMES).reverse();
      // Work without a priority isn't more or less urgent than anything.
      return (item) => holds(item.priority === "none" ? null : order.indexOf(item.priority), operator, order.indexOf(option.value));
    }
    return itemFilter({ text: "", rules: [{ field: filter, is_not: operator === "!=", values: [option.value] }] }, this.around);
  }
}

/** Compares two dates or two numbers. Something empty is different from everything, and neither more nor less. */
function holds(found: string | number | null, operator: Operator, wanted: string | number): boolean {
  if (found === null) return operator === "!=";
  switch (operator) {
    case "=":
      return found === wanted;
    case "!=":
      return found !== wanted;
    case "<":
      return found < wanted;
    case "<=":
      return found <= wanted;
    case ">":
      return found > wanted;
    default:
      return found >= wanted;
  }
}

/** Reads a search. If there is a mistake in it, `test` is missing and `problem` says what is wrong. */
export function readSearch(text: string, around: Surroundings): { test: Test | null; problem: string | null } {
  if (!text.trim()) return { test: null, problem: null };
  try {
    return { test: new Reader(text, around).whole(), problem: null };
  } catch (cause) {
    if (cause instanceof Mistake) return { test: null, problem: cause.message };
    throw cause;
  }
}

/** What could finish the text as it stands, each as the whole new text. */
export function suggestions(text: string, around: Surroundings): { word: string; text: string }[] {
  const reader = new Reader(text, around);
  try {
    reader.whole();
  } catch (cause) {
    if (!(cause instanceof Mistake)) throw cause;
  }
  const { from, words } = reader.expected;
  const begun = text.slice(from).toLowerCase().replace(/^"/, "");
  const gap = from > 0 && from === text.length && !/[\s(]$/.test(text) ? " " : "";
  return words
    .filter((word) => word.toLowerCase().replace(/^"/, "").startsWith(begun) && word.toLowerCase() !== begun)
    .slice(0, 12)
    .map((word) => ({ word, text: `${text.slice(0, from)}${gap}${word} ` }));
}
