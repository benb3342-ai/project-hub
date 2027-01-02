// The saved views, search box and filters above the board, backlog, table and calendar.

import { useEffect, useState } from "react";
import { type Item, type Skill, api } from "./api";
import {
  type FilterField,
  type Filters,
  NO_FILTERS,
  type Rule,
  type Surroundings,
  activeRules,
  fieldName,
  filterFields,
  isDateField,
  isRange,
  itemFilter,
  nameOf,
  optionsFor,
} from "./filter-rules";
import { useProject } from "./project";
import { readSearch } from "./query";
import { TypedSearch } from "./typed-search";
import { Popover } from "./ui";
import { ViewMenu } from "./views";

/** The filters that are always there. The rest are under "More filters" until they're used. */
const ALWAYS_SHOWN: FilterField[] = ["state", "type", "assignee", "priority", "team"];

/** What filters need to know. There are no skills until the server has answered. */
export function useSurroundings(): Surroundings & { skills: Skill[] } {
  const { project, items, account } = useProject();
  const [skills, setSkills] = useState<Skill[]>([]);
  useEffect(() => void api<Skill[]>("GET", "/skills").then(setSkills, () => {}), []);
  return { project, items, account, skills };
}

/** Returns the work items that pass some filters. */
export function useMatching(filters: Filters, surroundings: Surroundings): Item[] {
  const { project, items } = surroundings;
  const { text } = filters;
  // The server searches descriptions too, which the lists here don't hold.
  const [found, setFound] = useState<Set<number> | null>(null);

  // `items` changes whenever the project reloads, so new work is searched too.
  useEffect(() => {
    if (!text.trim()) {
      setFound(null);
      return;
    }
    let current = true;
    const timer = setTimeout(async () => {
      const matches = await api<Item[]>("GET", `/projects/${project.id}/items?q=${encodeURIComponent(text)}`).catch(() => null);
      if (current && matches) setFound(new Set(matches.map((item) => item.id)));
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [text, project.id, items]);

  const passes = itemFilter(filters, surroundings);
  const { test } = readSearch(filters.query ?? "", surroundings);
  return items.filter((item) => (!found || found.has(item.id)) && passes(item) && (!test || test(item)));
}

/** Returns the filter bar, the filters themselves, the work items that pass them, and the skills there are. */
export function useFilters() {
  const { project, filters, setFilters } = useProject();
  const { text } = filters;
  const surroundings = useSurroundings();
  const visible = useMatching(filters, surroundings);
  const { skills } = surroundings;
  /** A filter chosen from "More filters" that has nothing picked yet. */
  const [added, setAdded] = useState<FilterField | null>(null);

  const [isOpen, setOpen] = useState(false);
  const [isTyping, setTyping] = useState(false);
  const query = filters.query ?? "";
  const used = activeRules(filters).map((rule) => rule.field);
  const active = Boolean(text.trim() || query.trim()) || used.length > 0;

  // Leave out filters that this project has nothing to choose from.
  const available = filterFields(project).filter((field) => {
    if (field === "team") return project.teams.length > 1;
    if (field === "label") return project.labels.length > 0;
    if (field === "sprint") return project.sprints.length > 0;
    if (field === "milestone") return project.milestones.length > 0;
    return field !== "skill" || skills.length > 0;
  });
  const isShown = (field: FilterField) =>
    used.includes(field) || field === added || (ALWAYS_SHOWN.includes(field) && available.includes(field));
  const more = available.filter((field) => !isShown(field));

  function setRule(rule: Rule) {
    const others = filters.rules.filter((other) => other.field !== rule.field);
    setFilters({ ...filters, rules: [...others, rule] });
  }

  const inUse = used.length + (query.trim() ? 1 : 0);
  const bar = (
    <search className={isOpen ? "filters open" : "filters"}>
      {/* A phone has no room for the rest until someone asks for it. */}
      <button className="phone-only" aria-expanded={isOpen} onClick={() => setOpen(!isOpen)}>
        Filters{inUse > 0 && ` (${inUse})`}
      </button>
      <ViewMenu />
      <input
        type="search"
        placeholder="Search"
        aria-label="Search work items"
        value={text}
        onChange={(event) => setFilters({ ...filters, text: event.target.value })}
      />
      {filterFields(project).filter(isShown).map((field) => (
        <FilterButton
          key={field}
          rule={filters.rules.find((rule) => rule.field === field) ?? { field, is_not: false, values: [] }}
          surroundings={surroundings}
          startOpen={field === added}
          onChange={setRule}
          onClose={() => setAdded(null)}
        />
      ))}
      {(more.length > 0 || !(isTyping || query)) && (
        <Popover label="More filters">
          {(close) => (
            <ul className="menu">
              {!(isTyping || query) && (
                <li>
                  <button
                    className="quiet"
                    onClick={() => {
                      close();
                      setTyping(true);
                    }}
                  >
                    Type a search…
                  </button>
                </li>
              )}
              {more.map((field) => (
                <li key={field}>
                  <button
                    className="quiet"
                    onClick={() => {
                      close();
                      setAdded(field);
                    }}
                  >
                    {fieldName(field, project)}
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Popover>
      )}
      {active && (
        <button className="quiet" onClick={() => setFilters(NO_FILTERS)}>
          Clear
        </button>
      )}
      {(isTyping || query) && (
        <TypedSearch
          text={query}
          surroundings={surroundings}
          count={visible.length}
          onChange={(next) => setFilters({ ...filters, query: next })}
          onClose={() => {
            setTyping(false);
            setFilters({ ...filters, query: "" });
          }}
        />
      )}
    </search>
  );
  return { bar, visible, active, filters, skills };
}

function FilterButton(props: {
  rule: Rule;
  surroundings: Surroundings;
  startOpen: boolean;
  onChange: (rule: Rule) => void;
  onClose: () => void;
}) {
  const { rule, onChange } = props;
  const { field, is_not, values } = rule;
  const [search, setSearch] = useState("");
  const options = optionsFor(field, props.surroundings);
  const listed = options.filter((option) => option.name.toLowerCase().includes(search.trim().toLowerCase()));
  const [from = "", to = ""] = values.find(isRange)?.split("..") ?? [];
  const { project } = props.surroundings;
  const name = fieldName(field, project);

  const chosen = values.length > 2 ? `${values.length} chosen` : values.map((value) => nameOf(value, options)).join(" or ");
  const label = values.length === 0 ? name : `${name}: ${is_not ? "not " : ""}${chosen}`;

  function setRange(start: string, end: string) {
    const others = values.filter((value) => !isRange(value));
    onChange({ ...rule, values: start || end ? [...others, `${start}..${end}`] : others });
  }

  return (
    <Popover label={label} isActive={values.length > 0} startOpen={props.startOpen} onClose={props.onClose}>
      {() => (
        <div className="filter-choices" role="group" aria-label={name}>
          <div className="segments" role="group" aria-label="Keep or leave out">
            {[false, true].map((not) => (
              <button key={String(not)} aria-pressed={is_not === not} onClick={() => onChange({ ...rule, is_not: not })}>
                {not ? "Is not" : "Is"}
              </button>
            ))}
          </div>
          {options.length > 10 && (
            <input type="search" placeholder="Find" aria-label={`Find in ${name}`} value={search} onChange={(event) => setSearch(event.target.value)} />
          )}
          <ul>
            {listed.map((option) => (
              <li key={option.value}>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={values.includes(option.value)}
                    onChange={(event) =>
                      onChange({
                        ...rule,
                        values: event.target.checked ? [...values, option.value] : values.filter((value) => value !== option.value),
                      })
                    }
                  />
                  {option.name}
                </label>
              </li>
            ))}
          </ul>
          {isDateField(field, project) && (
            <div className="pair">
              <label>
                From <input type="date" value={from} max={to || undefined} onChange={(event) => setRange(event.target.value, to)} />
              </label>
              <label>
                To <input type="date" value={to} min={from || undefined} onChange={(event) => setRange(from, event.target.value)} />
              </label>
            </div>
          )}
          {field === "parent" && <small className="muted">Includes everything beneath it.</small>}
          {values.length > 0 && (
            <button className="quiet" onClick={() => onChange({ field, is_not: false, values: [] })}>
              Remove this filter
            </button>
          )}
        </div>
      )}
    </Popover>
  );
}

