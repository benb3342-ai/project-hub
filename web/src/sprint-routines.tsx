// Lets a team's sprints start and finish by themselves.

import { useState } from "react";
import { type Team, api } from "./api";
import { addDays, dayNumber, weekday } from "./days";
import { useProject } from "./project";
import { Dialog, Field, Form, formatDate, textFrom, today } from "./ui";

const WEEKS = [1, 2, 3, 4, 5, 6, 7, 8];

const everyWeeks = (weeks: number) => (weeks === 1 ? "every week" : `every ${weeks} weeks`);

/** Says which teams' sprints run themselves. Project admins can change it. */
export function AutomaticSprints() {
  const { project, isAdmin } = useProject();
  const [isOpen, setOpen] = useState(false);
  const automatic = project.teams.filter((team) => team.sprint_weeks);
  const weeks = automatic[0]?.sprint_weeks;
  const words =
    automatic.length === 0 || !weeks
      ? "Automatic sprints: off"
      : project.teams.length === 1
        ? `Automatic sprints: ${everyWeeks(weeks)}`
        : `Automatic sprints: on for ${automatic.length} of ${project.teams.length} teams`;
  if (!isAdmin) return automatic.length > 0 && <span className="muted">{words}</span>;
  return (
    <>
      <button onClick={() => setOpen(true)}>{words}</button>
      {isOpen && (
        <Dialog title="Automatic sprints" onClose={() => setOpen(false)}>
          <p>
            Each sprint starts and ends on its dates without anyone pressing a button. Unfinished work moves to the next one, which is made for
            you if it isn't there yet.
          </p>
          {project.teams.map((team) => (
            <Routine key={team.id} team={team} onClose={() => setOpen(false)} />
          ))}
        </Dialog>
      )}
    </>
  );
}

function Routine({ team, onClose }: { team: Team; onClose: () => void }) {
  const { project, refresh } = useProject();
  const [isOn, setOn] = useState(team.sprint_weeks !== null);
  const sprints = project.sprints.filter((sprint) => sprint.team_id === team.id);
  const overdue = sprints.find((sprint) => sprint.status === "active" && sprint.end_date! < today());
  const needsStart = !sprints.some((sprint) => sprint.start_date && sprint.end_date);
  const title = project.teams.length > 1 ? team.name : "Start and finish sprints automatically";
  return (
    <Form
      submit="Save"
      onSubmit={async (data) => {
        if (isOn) await api("PUT", `/teams/${team.id}/sprint-routine`, { weeks: Number(data.get("weeks")), starts_on: textFrom(data, "starts_on") || null });
        else if (team.sprint_weeks) await api("DELETE", `/teams/${team.id}/sprint-routine`);
        await refresh();
        if (project.teams.length === 1) onClose();
      }}
    >
      <label className="check">
        <input type="checkbox" checked={isOn} onChange={(event) => setOn(event.target.checked)} /> {title}
      </label>
      {isOn && (
        <div className="pair">
          <Field label="Each new sprint lasts">
            <select name="weeks" defaultValue={team.sprint_weeks ?? 2}>
              {WEEKS.map((weeks) => (
                <option key={weeks} value={weeks}>
                  {weeks === 1 ? "1 week" : `${weeks} weeks`}
                </option>
              ))}
            </select>
          </Field>
          {needsStart && (
            <Field label="The first one starts">
              <input name="starts_on" type="date" required defaultValue={addDays(today(), (7 - weekday(dayNumber(today()))) % 7)} />
            </Field>
          )}
        </div>
      )}
      {isOn && !team.sprint_weeks && overdue && (
        <p>
          {overdue.name} was due to end on {formatDate(overdue.end_date!)}, so it will be completed as soon as you save.
        </p>
      )}
    </Form>
  );
}
