// Which days a project's people work, for the screens that show days.

import type { Holiday, Project } from "./api";
import { fromNumber, weekday } from "./days";

/** The holiday on a day, if there is one. Days are counted as in days.ts. */
export function holidayOn(project: Project, number: number): Holiday | undefined {
  const day = fromNumber(number);
  return project.holidays.find((holiday) => holiday.start_date <= day && holiday.end_date >= day);
}

/** The hours that people usually work on a day, which is none on a holiday. */
export const hoursOn = (project: Project, number: number): number =>
  holidayOn(project, number) ? 0 : (project.working_hours[weekday(number)] ?? 0);
