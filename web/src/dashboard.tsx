// A project's dashboard, and the two charts of how work flows at full size.

import { useState } from "react";
import { type Measure, type Panel, api } from "./api";
import { dragProps, useDropList } from "./drag";
import { FlowChart } from "./flow";
import { PanelForm } from "./panel-form";
import { PERIODS, PanelContent, panelTitle, settingsOf } from "./panels";
import { useProject } from "./project";
import { Link } from "./router";
import { ReportDocument, StatusReports } from "./status-reports";
import { MEASURES, TimesChart } from "./times";

const SCREENS = [
  { name: "", title: "Overview" },
  { name: "flow", title: "Cumulative flow" },
  { name: "times", title: "Cycle and lead time" },
  { name: "status", title: "Status reports" },
];

/** `reportId` is the status report that the address names, if any. */
export function DashboardPage({ screen, reportId }: { screen: string; reportId: number | null }) {
  const { project } = useProject();
  const shown = SCREENS.find(({ name }) => name === screen)?.name ?? "";
  return (
    <div className="page">
      <nav className="tabs sprint-screens" aria-label="Dashboard">
        {SCREENS.map(({ name, title }) => (
          <Link key={name} href={`/p/${project.key}/dashboard${name && `/${name}`}`} aria-current={name === shown ? "page" : undefined}>
            {title}
          </Link>
        ))}
      </nav>
      {shown === "" && <Dashboard />}
      {shown === "flow" && <FlowScreen />}
      {shown === "times" && <TimesScreen />}
      {shown === "status" && (reportId === null ? <StatusReports /> : <ReportDocument key={reportId} id={reportId} />)}
    </div>
  );
}

function Dashboard() {
  const { project, canEdit, attempt } = useProject();
  const [isChanging, setChanging] = useState(false);
  const [editing, setEditing] = useState<Panel | "new" | null>(null);
  const { panels } = project;
  const move = (panel: Panel, beforeId: number | null) => attempt(() => api("POST", `/panels/${panel.id}/move`, { before_id: beforeId }));
  const { target, listProps } = useDropList(panels, move);

  return (
    <>
      {canEdit && (
        <div className="toolbar">
          {isChanging && <span className="muted">Everyone in the project sees the same dashboard. Drag a panel by its name to move it.</span>}
          <span className="space" />
          {isChanging && <button onClick={() => setEditing("new")}>Add a panel</button>}
          <button className={isChanging ? "primary" : ""} onClick={() => setChanging(!isChanging)}>
            {isChanging ? "Done" : "Change dashboard"}
          </button>
        </div>
      )}
      {panels.length === 0 && <p className="muted">There is nothing on the dashboard{canEdit ? ". Choose Change dashboard, then Add a panel." : " yet."}</p>}
      <div className={`panels ${target === null ? "drop-end" : ""}`} {...(isChanging && listProps)}>
        {panels.map((panel, index) => {
          const title = panelTitle(panel, project);
          return (
            <article key={panel.id} data-item={panel.id} className={`dashboard-panel ${panel.is_wide ? "wide" : ""} ${target === panel.id ? "drop-before" : ""}`} aria-label={title}>
              <header className={isChanging ? "movable" : ""} {...dragProps(panel, isChanging, title)}>
                <h2>{title}</h2>
                {isChanging && (
                  <span className="panel-tools">
                    <button className="quiet" aria-label={`Move ${title} earlier`} disabled={index === 0} onClick={() => move(panel, panels[index - 1]!.id)}>
                      ↑
                    </button>
                    <button
                      className="quiet"
                      aria-label={`Move ${title} later`}
                      disabled={index === panels.length - 1}
                      onClick={() => move(panel, panels[index + 2]?.id ?? null)}
                    >
                      ↓
                    </button>
                    <button className="quiet" aria-label={`Edit ${title}`} onClick={() => setEditing(panel)}>
                      Edit
                    </button>
                    <button className="danger" aria-label={`Remove ${title}`} onClick={() => attempt(() => api("DELETE", `/panels/${panel.id}`))}>
                      Remove
                    </button>
                  </span>
                )}
              </header>
              <PanelContent panel={panel} />
            </article>
          );
        })}
      </div>
      {editing && <PanelForm panel={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
    </>
  );
}

/** Chooses a team, in projects with several, and how far back to look. */
function useChartChoices() {
  const { project } = useProject();
  const [teamId, setTeamId] = useState<number | undefined>();
  const [days, setDays] = useState(settingsOf({}).days);
  const choices = (
    <>
      {project.teams.length > 1 && (
        <label>
          Team{" "}
          <select value={teamId ?? ""} onChange={(event) => setTeamId(Number(event.target.value) || undefined)}>
            <option value="">Every team</option>
            {project.teams.map((team) => (
              <option key={team.id} value={team.id}>
                {team.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        Period{" "}
        <select value={days} onChange={(event) => setDays(Number(event.target.value))}>
          {PERIODS.map(([value, name]) => (
            <option key={value} value={value}>
              {name}
            </option>
          ))}
        </select>
      </label>
    </>
  );
  return { teamId, days, choices };
}

function FlowScreen() {
  const { teamId, days, choices } = useChartChoices();
  return (
    <>
      <div className="toolbar">{choices}</div>
      <FlowChart days={days} teamId={teamId} />
      <p className="muted explanation">
        Each band is a column, and its height is how much work was there at the end of the day. A band that keeps widening is where work is piling up. Epics,
        features and cancelled work aren't counted, and nor is work finished before the chart begins.
      </p>
    </>
  );
}

function TimesScreen() {
  const { teamId, days, choices } = useChartChoices();
  const [measure, setMeasure] = useState<Measure>("cycle");
  return (
    <>
      <div className="toolbar">
        <div className="segments" role="group" aria-label="What to measure">
          {(Object.keys(MEASURES) as Measure[]).map((option) => (
            <button key={option} aria-pressed={measure === option} onClick={() => setMeasure(option)}>
              {MEASURES[option].name}
            </button>
          ))}
        </div>
        {choices}
      </div>
      <TimesChart days={days} teamId={teamId} measure={measure} />
      <p className="muted explanation">
        {measure === "cycle"
          ? "Cycle time runs from when work first reached a column for work in progress until it was finished."
          : "Lead time runs from when work was added until it was finished."}{" "}
        It counts every day, including weekends. Half of the work took the typical time or less. Epics and features aren't counted, and nor is work that was
        already finished when it was added.
      </p>
    </>
  );
}
