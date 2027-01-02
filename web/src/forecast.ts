// Works out when unfinished work is likely to be done, from how much a team's latest sprints finished.

import type { Item, Sprint } from "./api";
import { addDays, dayNumber } from "./days";

/** A sprint that is running, planned, or only expected. Expected ones have no id. */
export interface ForecastSprint {
  id: number | null;
  name: string;
  start: string;
  end: string;
}

export interface Landing {
  item: Item;
  /** Its place in the list of sprints, or null if it is too far away to say. */
  sprint: number | null;
}

export interface Plan {
  sprints: ForecastSprint[];
  /** In the order that the work is likely to be done. */
  landings: Landing[];
}

/** How far ahead to look. Beyond this a forecast means very little. */
const MOST_SPRINTS = 26;

/** "Sprint 12" is followed by "Sprint 13". The server names sprints in the same way. */
export function nextName(name: string): string {
  const number = /\d+$/.exec(name)?.[0];
  return number ? `${name.slice(0, -number.length)}${Number(number) + 1}` : `${name} 2`;
}

/** The team's running and planned sprints, then as many more as it takes to get through the work. */
function sprintsFrom(sprints: Sprint[], today: string): (ForecastSprint & { isRunning: boolean })[] {
  const dated = sprints.filter((sprint) => sprint.start_date && sprint.end_date).sort((a, b) => a.start_date!.localeCompare(b.start_date!));
  const ahead = sprints
    .filter((sprint) => sprint.status !== "completed")
    .sort((a, b) => Number(b.status === "active") - Number(a.status === "active") || (a.start_date ?? "9").localeCompare(b.start_date ?? "9") || a.id - b.id);
  const last = dated.at(-1);
  // Two weeks, unless the team's own sprints say otherwise.
  const length = last ? dayNumber(last.end_date!) - dayNumber(last.start_date!) : 13;
  // Each starts on the same day of the week, so sprints from a Monday to a Friday leave out the weekend.
  const gap = Math.ceil((length + 1) / 7) * 7 - length;

  const found: (ForecastSprint & { isRunning: boolean })[] = [];
  let free = today;
  let name = last?.name ?? "Sprint 0";
  const add = (id: number | null, title: string, start: string, end: string, isRunning: boolean) => {
    found.push({ id, name: title, start, end, isRunning });
    name = title;
    free = addDays(end, gap);
  };
  for (const sprint of ahead) {
    const start = sprint.start_date ?? free;
    add(sprint.id, sprint.name, start, sprint.end_date ?? addDays(start, length), sprint.status === "active");
  }
  // After a break, or an overdue sprint, new ones start from today.
  if (free < today) free = today;
  while (found.length < MOST_SPRINTS) add(null, nextName(name), free, addDays(free, length), false);
  return found;
}

/**
 * Goes through the sprints in turn. Each has room for `speed`: first for what didn't fit in the one before,
 * then for its own work, then for the top of the backlog. Something large can take more than one sprint.
 */
export function forecast(options: {
  sprints: Sprint[];
  /** Unfinished work in the order it will be done. */
  work: Item[];
  /** How much of it each sprint finishes. */
  speed: number;
  /** How much the running sprint has finished already. */
  doneSoFar: number;
  sizeOf: (item: Item) => number;
  today: string;
}): Plan {
  const { work, speed, sizeOf } = options;
  const sprints = sprintsFrom(options.sprints, options.today);
  const planned = new Set(sprints.map((sprint) => sprint.id));
  const backlog = work.filter((item) => item.sprint_id === null || !planned.has(item.sprint_id));
  const landings: Landing[] = [];
  let queue: { item: Item; left: number }[] = [];

  for (const [index, sprint] of sprints.entries()) {
    const own = sprint.id === null ? [] : work.filter((item) => item.sprint_id === sprint.id);
    queue.push(...own.map((item) => ({ item, left: sizeOf(item) })));
    let room = Math.max(0, speed - (sprint.isRunning ? options.doneSoFar : 0));
    const fill = () => {
      while (queue[0] && queue[0].left <= room + 1e-9) {
        room -= queue[0].left;
        landings.push({ item: queue.shift()!.item, sprint: index });
      }
      if (queue[0]) {
        queue[0].left -= room;
        room = 0;
      }
    };
    fill();
    // A running sprint keeps to what it has. Later ones take more while they have room.
    while (!sprint.isRunning && queue.length === 0 && room > 1e-9 && backlog.length > 0) {
      const item = backlog.shift()!;
      queue.push({ item, left: sizeOf(item) });
      fill();
    }
  }
  const later = [...queue.map(({ item }) => item), ...backlog];
  landings.push(...later.map((item) => ({ item, sprint: null })));
  const used = Math.max(-1, ...landings.map(({ sprint }) => sprint ?? -1), ...sprints.map((sprint, index) => (sprint.id === null ? -1 : index)));
  return { sprints: sprints.slice(0, used + 1), landings };
}
