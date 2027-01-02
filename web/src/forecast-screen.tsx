// When the work that is left is likely to be done, from how fast the team has been going.

import { useMemo, useState } from "react";
import { type Item, type Team } from "./api";
import { round } from "./chart";
import { isLarge } from "./choices";
import { type ForecastSprint, forecast } from "./forecast";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { Problem, formatDate, formatShortDate, today } from "./ui";
import { type Velocity, amount, useTeam, useVelocity } from "./velocity";

/** How many of the latest sprints the cautious forecast takes the slowest of. */
const LOOKED_BACK = 6;
const TOO_FAR = "Too far ahead to say";

export function ForecastScreen() {
  const [team, choice] = useTeam();
  const { velocity, problem } = useVelocity(team?.id);
  return (
    <section>
      {choice && <div className="toolbar">{choice}</div>}
      {velocity && team ? <TeamForecast key={`${team.id} ${velocity.averaged}`} team={team} velocity={velocity} /> : <Problem message={problem} />}
    </section>
  );
}

function TeamForecast({ team, velocity }: { team: Team; velocity: Velocity }) {
  const { project, items, stateOf } = useProject();
  const isNew = velocity.averaged === 0;
  const mine = items.filter((item) => item.team_id === team.id && !isLarge(item));
  const sized = mine.filter((item) => item.points !== null);
  // A team that hasn't finished a sprint yet uses points if it has given any.
  const unit = isNew && sized.length > 0 ? "points" : velocity.unit;
  const typical = sized.length > 0 ? sized.reduce((sum, item) => sum + item.points!, 0) / sized.length : 1;
  const [speed, setSpeed] = useState(isNew ? "" : String(round(velocity.average)));

  const is = (item: Item, ...categories: string[]) => categories.includes(stateOf(item)?.category ?? "");
  const work = mine.filter((item) => !is(item, "done", "cancelled"));
  const running = project.sprints.find((sprint) => sprint.team_id === team.id && sprint.status === "active");
  const sizeOf = (item: Item) => (unit === "points" ? (item.points ?? typical) : 1);
  const doneSoFar = mine.filter((item) => item.sprint_id === running?.id && is(item, "done")).reduce((sum, item) => sum + (unit === "points" ? (item.points ?? 0) : 1), 0);
  const unsized = unit === "points" ? work.filter((item) => item.points === null).length : 0;

  const latest = velocity.sprints.slice(-LOOKED_BACK).map((sprint) => sprint.finished);
  const slowest = latest.length > 1 && Number(speed) === round(velocity.average) ? Math.min(...latest) : null;
  const plan = (rate: number) =>
    forecast({ sprints: project.sprints.filter((sprint) => sprint.team_id === team.id), work, speed: rate, doneSoFar, sizeOf, today: today() });
  const likely = useMemo(() => plan(Number(speed) || 0), [items, project, speed, unit]);
  const cautious = useMemo(() => (slowest === null ? null : plan(slowest)), [items, project, slowest, unit]);

  const landed = new Map(likely.landings.map(({ item, sprint }) => [item.id, sprint]));
  const late = new Map(cautious?.landings.map(({ item, sprint }) => [item.id, sprint]));
  const nameOf = (sprints: ForecastSprint[], index: number | null | undefined) => (index == null ? TOO_FAR : sprints[index]!.name);
  const beyond = likely.landings.filter(({ sprint }) => sprint === null);

  // An epic or feature is done when the last thing inside it is.
  const inside = (id: number): Item[] => items.filter((item) => item.parent_id === id).flatMap((item) => [item, ...inside(item.id)]);
  const large = items
    .filter((item) => isLarge(item) && !is(item, "done", "cancelled"))
    .map((item) => ({ item, left: inside(item.id).filter((other) => landed.has(other.id)) }))
    .filter(({ left }) => left.length > 0);
  const lastOf = (found: Map<number, number | null>, left: Item[]) =>
    left.some((item) => found.get(item.id) == null) ? null : Math.max(...left.map((item) => found.get(item.id)!));

  const row = (item: Item) => {
    const isLater = cautious && late.get(item.id) !== landed.get(item.id);
    return (
      <li key={item.id}>
        <Link className="row" href={withItem(item.key)}>
          <ItemIcon item={item} />
          <span className="key">{item.key}</span>
          <span className="title">{item.title}</span>
          {isLater && <span className="muted">or as late as {nameOf(cautious.sprints, late.get(item.id)).replace(TOO_FAR, "a year or more")}</span>}
          {unit === "points" && <span className="points">{item.points ?? "?"}</span>}
        </Link>
      </li>
    );
  };

  return (
    <>
      <div className="toolbar forecast-speed">
        <label>
          {unit === "points" ? "Points" : "Items"} finished in a sprint{" "}
          <input type="number" min="0" step="any" value={speed} onChange={(event) => setSpeed(event.target.value)} />
        </label>
        {!isNew && Number(speed) !== round(velocity.average) && (
          <button className="quiet" onClick={() => setSpeed(String(round(velocity.average)))}>
            Use the average, {round(velocity.average)}
          </button>
        )}
      </div>
      <p className="muted">
        {isNew
          ? "This team hasn't completed a sprint yet, so enter your own guess."
          : `On average, the team finished ${amount(velocity.average, velocity.unit)} in ${velocity.averaged === 1 ? "its last sprint" : `each of its last ${velocity.averaged} sprints`}.`}{" "}
        {slowest !== null && `The later dates are for if every sprint is as slow as the slowest of the last ${latest.length}, which finished ${amount(slowest, velocity.unit)}. `}
        {unsized > 0 && `${unsized === 1 ? "1 item has" : `${unsized} items have`} no points, so ${unsized === 1 ? "it counts" : "they count"} as ${round(typical)}${unsized === 1 ? "" : " each"}, the team's average. `}
        It goes by the order of the backlog, and doesn't look at what is waiting for what.
      </p>
      {work.length === 0 && <p>There is no unfinished work to forecast.</p>}
      {work.length > 0 && Number(speed) > 0 && (
        <>
          {large.length > 0 && (
            <table className="forecast-large">
              <thead>
                <tr>
                  <th>Epic or feature</th>
                  <th className="number">Left to do</th>
                  <th>Likely to finish</th>
                  {cautious && <th>Or as late as</th>}
                </tr>
              </thead>
              <tbody>
                {large.map(({ item, left }) => (
                  <tr key={item.id}>
                    <td>
                      <ItemIcon item={item} /> <Link href={withItem(item.key)}>{item.title}</Link>
                    </td>
                    <td className="number">{left.length}</td>
                    <td>
                      <When sprints={likely.sprints} index={lastOf(landed, left)} />
                    </td>
                    {cautious && (
                      <td>
                        <When sprints={cautious.sprints} index={lastOf(late, left)} />
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {likely.sprints.map((sprint, index) => {
            const found = likely.landings.filter((landing) => landing.sprint === index).map(({ item }) => item);
            return (
              <section key={index} className="backlog-section" aria-label={sprint.name}>
                <header>
                  <h2>{sprint.name}</h2>
                  <span className="muted">
                    {formatShortDate(sprint.start)} to {formatDate(sprint.end)}
                    {sprint.id === null && " · Expected"}
                  </span>
                </header>
                <ul className="rows">{found.length > 0 ? found.map(row) : <li className="muted empty-row">Nothing is likely to be finished in this sprint.</li>}</ul>
              </section>
            );
          })}
          {beyond.length > 0 && (
            <section className="backlog-section" aria-label={TOO_FAR}>
              <header>
                <h2>{TOO_FAR}</h2>
              </header>
              <ul className="rows">{beyond.map(({ item }) => row(item))}</ul>
            </section>
          )}
        </>
      )}
    </>
  );
}

function When({ sprints, index }: { sprints: ForecastSprint[]; index: number | null }) {
  if (index === null) return <span className="muted">{TOO_FAR}</span>;
  const sprint = sprints[index]!;
  return (
    <>
      {sprint.name} <span className="muted">by {formatDate(sprint.end)}</span>
    </>
  );
}
