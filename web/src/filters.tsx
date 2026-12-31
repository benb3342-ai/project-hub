// The search box and filters above the board and backlog.

import { useEffect, useState } from "react";
import { type Item, type ItemType, api } from "./api";
import { useProject } from "./project";
import { TYPE_NAMES } from "./ui";

/** Returns the filter bar, the work items that pass it, and the chosen team (null for all of them). */
export function useFilters() {
  const { project, items } = useProject();
  const [text, setText] = useState("");
  const [type, setType] = useState("");
  const [assignee, setAssignee] = useState("");
  const [label, setLabel] = useState("");
  const [team, setTeam] = useState("");
  // The server searches descriptions too, which the lists here don't hold.
  const [found, setFound] = useState<Set<number> | null>(null);

  useEffect(() => {
    if (!text.trim()) {
      setFound(null);
      return;
    }
    let current = true;
    const timer = setTimeout(async () => {
      const matches = await api<Item[]>("GET", `/projects/${project.id}/items?q=${encodeURIComponent(text)}`).catch(() => []);
      if (current) setFound(new Set(matches.map((item) => item.id)));
    }, 200);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [text, project.id]);

  const visible = items.filter(
    (item) =>
      (!found || found.has(item.id)) &&
      (!type || item.type === type) &&
      (!assignee || String(item.assignee_id ?? "nobody") === assignee) &&
      (!label || item.label_ids.includes(Number(label))) &&
      (!team || item.team_id === Number(team)),
  );
  const active = Boolean(text || type || assignee || label || team);

  const bar = (
    <search className="filters">
      <input type="search" placeholder="Search" aria-label="Search work items" value={text} onChange={(event) => setText(event.target.value)} />
      {project.teams.length > 1 && (
        <select aria-label="Team" value={team} onChange={(event) => setTeam(event.target.value)}>
          <option value="">All teams</option>
          {project.teams.map((option) => (
            <option key={option.id} value={option.id}>
              {option.name}
            </option>
          ))}
        </select>
      )}
      <select aria-label="Type" value={type} onChange={(event) => setType(event.target.value)}>
        <option value="">All types</option>
        {(Object.keys(TYPE_NAMES) as ItemType[]).map((name) => (
          <option key={name} value={name}>
            {TYPE_NAMES[name]}
          </option>
        ))}
      </select>
      <select aria-label="Person" value={assignee} onChange={(event) => setAssignee(event.target.value)}>
        <option value="">Everyone</option>
        <option value="nobody">Unassigned</option>
        {project.members.map((member) => (
          <option key={member.id} value={member.id}>
            {member.name}
          </option>
        ))}
      </select>
      {project.labels.length > 0 && (
        <select aria-label="Label" value={label} onChange={(event) => setLabel(event.target.value)}>
          <option value="">All labels</option>
          {project.labels.map((option) => (
            <option key={option.id} value={option.id}>
              {option.name}
            </option>
          ))}
        </select>
      )}
      {active && (
        <button
          className="quiet"
          onClick={() => {
            setText("");
            setType("");
            setAssignee("");
            setLabel("");
            setTeam("");
          }}
        >
          Clear
        </button>
      )}
    </search>
  );
  return { bar, visible, active, teamId: team ? Number(team) : null };
}
