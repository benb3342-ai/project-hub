// Planning poker: everyone picks a card in secret, then all the cards are shown at once.

import { useCallback, useEffect, useState } from "react";
import { type Item, type PokerRound, type Team, api, messageOf } from "./api";
import { isLarge } from "./choices";
import { ItemIcon, useProject } from "./project";
import { Link, withItem } from "./router";
import { Avatar, Problem } from "./ui";
import { useTeam } from "./velocity";

/** The cards that most teams use. Null is for someone who isn't sure. */
const CARDS = [0, 0.5, 1, 2, 3, 5, 8, 13, 20, 40, 100, null];
/** How often to look for what other people have done, in milliseconds. */
const LOOK_EVERY = 2000;

const face = (points: number | null) => (points === null ? "?" : points === 0.5 ? "½" : String(points));

export function PokerScreen() {
  const [team, choice] = useTeam();
  return (
    <section>
      {choice && <div className="toolbar">{choice}</div>}
      {team && <Table key={team.id} team={team} />}
    </section>
  );
}

function Table({ team }: { team: Team }) {
  const { project, items, canEdit, stateOf, refresh } = useProject();
  const [round, setRound] = useState<PokerRound | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isEverything, setEverything] = useState(false);
  const path = `/teams/${team.id}/poker`;
  const look = useCallback(async () => setRound(await api<PokerRound>("GET", path)), [path]);

  useEffect(() => {
    look().catch((cause) => setProblem(messageOf(cause)));
    const timer = setInterval(() => {
      if (!document.hidden) look().catch(() => {});
    }, LOOK_EVERY);
    return () => clearInterval(timer);
  }, [look]);

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await look().catch(() => {});
  }

  // What is planned soonest comes first, then the backlog in its own order.
  const order = (item: Item) => {
    const sprint = project.sprints.find((option) => option.id === item.sprint_id);
    return sprint ? (sprint.status === "active" ? 0 : 1) : 2;
  };
  const work = items
    .filter((item) => item.team_id === team.id && !isLarge(item) && !item.is_private && !["done", "cancelled"].includes(stateOf(item)?.category ?? ""))
    .sort((a, b) => order(a) - order(b));
  const waiting = work.filter((item) => isEverything || item.points === null);
  const current = items.find((item) => item.id === round?.item_id);
  // Someone else may have only just added it.
  const isMissing = Boolean(round?.item_id) && !current;
  useEffect(() => void (isMissing && refresh().catch(() => {})), [isMissing, round?.item_id, refresh]);
  const next = work.find((item) => item.points === null && item.id !== current?.id);
  const choose = (item: Item) => attempt(() => api("PUT", path, { item_id: item.id }));

  async function agree(item: Item, points: number) {
    await attempt(async () => {
      await api("PATCH", `/items/${item.id}`, { points });
      if (next) await api("PUT", path, { item_id: next.id });
      else await api("DELETE", path);
      await refresh();
    });
  }

  if (!round) return <Problem message={problem} />;
  return (
    <div className="poker">
      <div>
        <Problem message={problem} />
        {current ? (
          <Round
            key={current.id}
            round={round}
            item={current}
            team={team}
            canEdit={canEdit}
            onPick={(points) => attempt(() => api("PUT", `${path}/card`, { item_id: current.id, points }))}
            onShow={() => attempt(() => api("POST", `${path}/show`))}
            onAgain={() => choose(current)}
            onAgree={(points) => agree(current, points)}
            onStop={() => attempt(() => api("DELETE", path))}
          />
        ) : (
          <div className="empty">
            <p>Everyone opens this screen, and someone picks a piece of work. Each person then chooses a card, which stays secret until you show them all.</p>
            {canEdit && next && (
              <button className="primary" onClick={() => choose(next)}>
                Start with {next.key}
              </button>
            )}
          </div>
        )}
      </div>
      <section aria-label="Work to estimate">
        <h2>
          To estimate <span className="muted">{waiting.length}</span>
        </h2>
        <label className="check">
          <input type="checkbox" checked={isEverything} onChange={(event) => setEverything(event.target.checked)} /> Include work that has points
        </label>
        {waiting.length === 0 && <p className="muted">Everything has been estimated.</p>}
        <ul className="rows poker-work">
          {waiting.map((item) => (
            <li key={item.id}>
              <button className="row" disabled={!canEdit} aria-pressed={item.id === current?.id} onClick={() => choose(item)}>
                <ItemIcon item={item} />
                <span className="key">{item.key}</span>
                <span className="title">{item.title}</span>
                {item.points !== null && <span className="points">{item.points}</span>}
              </button>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function Round(props: {
  round: PokerRound;
  item: Item;
  team: Team;
  canEdit: boolean;
  onPick: (points: number | null) => Promise<void>;
  onShow: () => Promise<void>;
  onAgain: () => Promise<void>;
  onAgree: (points: number) => Promise<void>;
  onStop: () => Promise<void>;
}) {
  const { round, item, canEdit } = props;
  const { project, account } = useProject();
  const mine = round.cards.find((card) => card.user_id === account.id);
  const waitingFor = project.members.filter(
    (member) => member.is_active && props.team.member_ids.includes(member.id) && !round.cards.some((card) => card.user_id === member.id),
  );
  return (
    <>
      <p className="poker-item">
        <ItemIcon item={item} /> <Link href={withItem(item.key)}>{item.key}</Link> <strong>{item.title}</strong>
      </p>
      {canEdit && !round.is_shown && (
        <div className="poker-hand" role="group" aria-label="Your card">
          {CARDS.map((points) => (
            <button
              key={face(points)}
              aria-label={points === null ? "Not sure" : face(points)}
              title={points === null ? "Not sure" : undefined}
              aria-pressed={mine !== undefined && mine.points === points}
              onClick={() => props.onPick(points)}
            >
              {face(points)}
            </button>
          ))}
        </div>
      )}
      <ul className="poker-cards" aria-label="Everyone's cards">
        {round.cards.map((card) => (
          <li key={card.user_id}>
            <span className={round.is_shown ? "poker-card shown" : "poker-card"}>{round.is_shown ? face(card.points) : "✓"}</span>
            <span>{card.user_name}</span>
            {!round.is_shown && <span className="muted">has chosen</span>}
          </li>
        ))}
        {!round.is_shown &&
          waitingFor.map((member) => (
            <li key={member.id}>
              <span className="poker-card waiting">
                <Avatar name={member.name} />
              </span>
              <span>{member.name}</span>
              <span className="muted">is thinking</span>
            </li>
          ))}
      </ul>
      {round.is_shown ? (
        <Outcome {...props} />
      ) : (
        canEdit && (
          <div className="buttons">
            <button className="primary" disabled={round.cards.length === 0} onClick={props.onShow}>
              Show the cards
            </button>
            <button onClick={props.onStop}>Stop estimating</button>
          </div>
        )
      )}
    </>
  );
}

/** What everyone said, and a way to settle it. */
function Outcome({ round, canEdit, onAgain, onAgree }: { round: PokerRound; canEdit: boolean; onAgain: () => Promise<void>; onAgree: (points: number) => Promise<void> }) {
  const sure = round.cards.filter((card) => card.points !== null).sort((a, b) => a.points! - b.points!);
  const lowest = sure[0];
  const highest = sure.at(-1);
  const agreed = lowest !== undefined && lowest.points === highest!.points;
  const names = (points: number) => sure.filter((card) => card.points === points).map((card) => card.user_name).join(" and ");
  const options = [...new Set(sure.map((card) => card.points!))];
  return (
    <>
      <p role="status">
        {!lowest
          ? "Nobody is sure yet. Talk about what would help, then estimate it again."
          : agreed
            ? `Everyone who chose said ${face(lowest.points)}.`
            : `${names(lowest.points!)} said ${face(lowest.points)} and ${names(highest!.points!)} said ${face(highest!.points)}. Ask them why, then agree on one or estimate it again.`}
      </p>
      {canEdit && (
        <div className="buttons">
          {options.map((points) => (
            <button key={points} className={agreed ? "primary" : ""} onClick={() => onAgree(points)}>
              Agree on {face(points)}
            </button>
          ))}
          <button onClick={onAgain}>Estimate it again</button>
        </div>
      )}
    </>
  );
}
