// The Admin page's list of holidays, which every project leaves out of its working days.

import { useCallback, useEffect, useState } from "react";
import { type Holiday, api, messageOf } from "./api";
import { ConfirmButton, Field, Form, Problem, count, formatDate, formatShortDate, textFrom, today } from "./ui";

export function Holidays() {
  const [holidays, setHolidays] = useState<Holiday[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [start, setStart] = useState("");
  const refresh = useCallback(async () => setHolidays(await api<Holiday[]>("GET", "/holidays")), []);
  useEffect(() => void refresh().catch((cause) => setProblem(messageOf(cause))), [refresh]);

  const thisYear = Number(today().slice(0, 4));
  const coming = holidays.filter((holiday) => holiday.end_date >= today());
  const past = holidays.length - coming.length;

  return (
    <section>
      <h2>Holidays</h2>
      <p className="muted">
        Days when nobody works, such as bank holidays. Every project leaves them out when it turns hours into dates and works out who has time. Work that
        already has dates stays where it is. People add their own days off under Sprints, in Capacity.
      </p>
      <Problem message={problem} />
      <ul className="settings-list" aria-label="Holidays">
        {coming.map((holiday) => (
          <li key={holiday.id}>
            <span className="grow">{holiday.name}</span>
            <span className="muted">
              {holiday.start_date !== holiday.end_date && `${formatShortDate(holiday.start_date)} to `}
              {formatDate(holiday.end_date)}
            </span>
            <ConfirmButton
              label="Delete"
              question={`Delete ${holiday.name}, ${formatDate(holiday.start_date)}?`}
              onConfirm={async () => {
                await api("DELETE", `/holidays/${holiday.id}`);
                await refresh();
              }}
            />
          </li>
        ))}
      </ul>
      {coming.length === 0 && <p className="muted">No holidays are coming up.</p>}
      {past > 0 && <p className="muted">{count(past, "holiday")} in the past {past === 1 ? "isn't" : "aren't"} shown.</p>}

      <Form
        className="inline-form"
        submit="Add bank holidays"
        onSubmit={async (data) => {
          const year = Number(data.get("year"));
          const { added } = await api<{ added: number }>("POST", "/holidays/bank", { year });
          setNotice(added > 0 ? `Added ${count(added, "bank holiday")} for ${year}.` : `The bank holidays for ${year} are already here.`);
          await refresh();
        }}
      >
        <label>
          England and Wales, in{" "}
          <select name="year" aria-label="Year of bank holidays" defaultValue={thisYear}>
            {[0, 1, 2, 3].map((years) => (
              <option key={years}>{thisYear + years}</option>
            ))}
          </select>
        </label>
      </Form>
      {notice && (
        <p className="muted" role="status">
          {notice}
        </p>
      )}

      <Form
        submit="Add holiday"
        clearAfter
        onSubmit={async (data) => {
          await api("POST", "/holidays", { name: textFrom(data, "name"), start_date: textFrom(data, "start_date"), end_date: textFrom(data, "end_date") });
          setStart("");
          await refresh();
        }}
      >
        <div className="pair holiday-form">
          <Field label="Another holiday">
            <input name="name" required maxLength={100} placeholder="Christmas closure" />
          </Field>
          <Field label="First day">
            <input name="start_date" type="date" required value={start} onChange={(event) => setStart(event.target.value)} />
          </Field>
          <Field label="Last day (if more than one)">
            <input name="end_date" type="date" min={start} />
          </Field>
        </div>
      </Form>
    </section>
  );
}
