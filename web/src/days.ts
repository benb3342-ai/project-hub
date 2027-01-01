// Sums with days, which are text in the form 2027-01-31 or a count of days since 1970.

const DAY = 86_400_000;

export const dayNumber = (day: string) => Math.round(Date.parse(day) / DAY);
export const fromNumber = (number: number) => new Date(number * DAY).toISOString().slice(0, 10);
export const addDays = (day: string, count: number) => fromNumber(dayNumber(day) + count);
/** Monday is 0. */
export const weekday = (number: number) => (new Date(number * DAY).getUTCDay() + 6) % 7;
export const MONTH = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric", timeZone: "UTC" });
