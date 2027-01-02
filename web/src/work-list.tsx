// Live lists of work in wiki pages.
//
// A page keeps each list as a few lines that people can read and change by hand:
//
//   ```work
//   Status: In progress, To do
//   Person: Me
//   ```
//
// "Search: due < friday" uses the search language.
// "List: Overdue" shows one of the ready-made lists, and "View: Name" a view shared with the project.

import { useState } from "react";
import type { Project } from "./api";
import { type Filters, type FilterField, type Rule, type Surroundings, fieldName, filterFields, optionsFor, withoutDeletedFields } from "./filter-rules";
import { useMatching, useSurroundings } from "./filters";
import { LISTS, Rows, useWork } from "./panels";
import { useProject } from "./project";
import { readSearch } from "./query";
import { Link } from "./router";
import { Dialog, Field, Form, textFrom } from "./ui";

/** How much of a list to show. */
const MOST_LISTED = 25;

type ListName = Exclude<keyof typeof LISTS, "view">;
const READY_MADE = Object.entries(LISTS).filter(([list]) => list !== "view") as [ListName, string][];

const isCalled = (name: string, words: string) => name.toLowerCase() === words.trim().toLowerCase();

/** What a list asks for, or what is wrong with it. */
interface Wanted {
  list: ListName | null;
  filters: Filters;
  problem: string | null;
}

const sharedViews = (project: Project) => project.views.filter((view) => view.is_shared);

/** Finds what a line asks for among a field's choices. */
function readRule(field: FilterField, words: string, surroundings: Surroundings): Rule | string {
  const options = optionsFor(field, surroundings);
  // Parents are written as just WEB-12, so that a new title doesn't matter.
  const valueOf = (name: string) => options.find((option) => isCalled(option.name, name) || (field === "parent" && isCalled(option.name.split(" ")[0]!, name)))?.value;
  const isNot = valueOf(words) === undefined && /^not\s/i.test(words);
  const wanted = isNot ? words.slice(4).trim() : words;
  const whole = valueOf(wanted);
  if (whole !== undefined) return { field, is_not: isNot, values: [whole] };
  const values: string[] = [];
  for (const name of wanted.split(",")) {
    const value = valueOf(name);
    if (value === undefined) {
      const some = options.slice(0, 10).map((option) => option.name).join(", ");
      return `${fieldName(field, surroundings.project)} can't be "${name.trim()}" in this project. ${some && `It can be: ${some}${options.length > 10 ? " and more" : ""}.`}`;
    }
    values.push(value);
  }
  return { field, is_not: isNot, values };
}

function readLines(text: string, surroundings: Surroundings): Wanted {
  const { project } = surroundings;
  const wanted: Wanted = { list: null, filters: { text: "", rules: [] }, problem: null };
  const stop = (problem: string): Wanted => ({ ...wanted, problem });
  const lines = text.split("\n").filter((line) => line.trim());
  if (lines.length === 0) return stop('This list of work is empty. Add a line such as "List: Overdue".');

  for (const line of lines) {
    const [, name = "", words = ""] = /^([^:]*):(.*)$/.exec(line) ?? [];
    const value = words.trim();
    // The project's own fields can have a colon in their name.
    const field = filterFields(project).find((option) => line.trim().toLowerCase().startsWith(`${fieldName(option, project).toLowerCase()}:`));
    if (isCalled("List", name)) {
      const found = READY_MADE.find(([, title]) => isCalled(title, value));
      if (!found) return stop(`There is no list called "${value}". Choose from: ${READY_MADE.map(([, title]) => title).join(", ")}.`);
      wanted.list = found[0];
    } else if (isCalled("View", name)) {
      const view = sharedViews(project).find((option) => isCalled(option.name, value));
      if (!view) return stop(`There is no view called "${value}" shared with this project.`);
      // Rules about fields that have been deleted would hide everything.
      const { text, rules, query } = withoutDeletedFields(view.filters, project);
      wanted.filters = { text, rules: [...rules, ...wanted.filters.rules], query };
    } else if (isCalled("Search", name)) {
      const { problem } = readSearch(value, surroundings);
      if (problem) return stop(`The search in this list of work has a mistake. ${problem}`);
      wanted.filters.query = value;
    } else if (field) {
      const rule = readRule(field, line.trim().slice(fieldName(field, project).length + 1).trim(), surroundings);
      if (typeof rule === "string") return stop(rule);
      wanted.filters.rules.push(rule);
    } else {
      return stop(`This list of work has a line that isn't understood: "${line.trim()}".`);
    }
  }
  return wanted;
}

/** A list as it shows on a page. `text` is its lines. */
export function LiveWork({ text }: { text: string }) {
  const { project, setFilters } = useProject();
  const work = useWork();
  const surroundings = useSurroundings();
  const { list, filters, problem } = readLines(text, surroundings);
  const visible = useMatching(filters, surroundings);
  if (problem) return <p className="work-list problem">{problem}</p>;
  const passing = new Set(visible);
  return (
    <div className="work-list">
      <Rows
        items={list ? work[list].filter((item) => passing.has(item)) : visible}
        most={MOST_LISTED}
        showsStatus
        more={
          !list && (
            <Link href={`/p/${project.key}/table`} onClick={() => setFilters(filters)}>
              Open in the table
            </Link>
          )
        }
      />
    </div>
  );
}

/** What the form can ask about. Anything else can be added to the page by hand. */
const ASKED: FilterField[] = ["state", "type", "assignee", "priority", "label", "sprint", "milestone", "parent"];
const MATCHING = "matching";
const TYPED = "typed";

/** Asks what a new list should show, and gives the lines to put in the page. */
export function WorkListForm({ onClose, onAdd }: { onClose: () => void; onAdd: (block: string) => void }) {
  const surroundings = useSurroundings();
  const { project } = surroundings;
  const [search, setSearch] = useState("");
  const { problem } = readSearch(search, surroundings);
  const [show, setShow] = useState(`List: ${LISTS.overdue}`);
  const views = sharedViews(project);
  const fields = [...ASKED, ...project.fields.filter((field) => field.kind === "choice").map((field) => `field:${field.id}` as const)]
    .map((field) => ({ field, name: fieldName(field, project), options: optionsFor(field, surroundings) }))
    // Nothing to choose from but "none".
    .filter(({ options }) => options.some((option) => option.value !== "none" && option.value !== "running"));

  async function add(data: FormData) {
    if (show === TYPED && (problem || !search.trim())) throw new Error(problem ?? "Type a search first.");
    const lines =
      show === TYPED ? [`Search: ${search.trim()}`] : show === MATCHING ? fields.flatMap(({ field, name }) => (textFrom(data, field) ? [`${name}: ${textFrom(data, field)}`] : [])) : [show];
    if (lines.length === 0) throw new Error("Choose at least one thing for the work to match.");
    onAdd(`\`\`\`work\n${lines.join("\n")}\n\`\`\``);
  }

  return (
    <Dialog title="Add a list of work" onClose={onClose}>
      <Form submit="Add list" onCancel={onClose} onSubmit={add}>
        <Field label="Show" hint="The list keeps itself up to date.">
          <select value={show} onChange={(event) => setShow(event.target.value)}>
            {READY_MADE.map(([list, title]) => (
              <option key={list} value={`List: ${title}`}>
                {title}
              </option>
            ))}
            {views.length > 0 && (
              <optgroup label="Views shared with the project">
                {views.map((view) => (
                  <option key={view.id} value={`View: ${view.name}`}>
                    {view.name}
                  </option>
                ))}
              </optgroup>
            )}
            <option value={MATCHING}>Work that matches…</option>
            <option value={TYPED}>A typed search…</option>
          </select>
        </Field>
        {show === TYPED && (
          <Field label="Search" hint={problem ?? "Such as: priority >= high and is not finished"}>
            <input value={search} spellCheck={false} maxLength={2000} placeholder="person = me and due < friday" onChange={(event) => setSearch(event.target.value)} />
          </Field>
        )}
        {show === MATCHING &&
          fields.map(({ field, name, options }) => (
            <Field key={field} label={name}>
              <select name={field}>
                <option value="">Any</option>
                {options.map((option) => (
                  <option key={option.value} value={field === "parent" && option.value !== "none" ? option.name.split(" ")[0] : option.name}>
                    {option.name}
                  </option>
                ))}
              </select>
            </Field>
          ))}
      </Form>
    </Dialog>
  );
}
