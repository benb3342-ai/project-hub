// The timer: one clock for each person, started on a work item and shown in the sidebar on every screen.

import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import { Link } from "./router";
import { ConfirmButton, Dialog, Field, Form, addressOf, textFrom, today } from "./ui";

export interface Running {
  started_at: string;
  /** Empty if the person can't open the work any more. */
  item_id: number | null;
  key: string | null;
  title: string | null;
}

/** How often to look for a timer started in another window. */
const REFRESH_EVERY = 60_000;
const CHANGED = "timer-changed";
const tellEveryone = () => window.dispatchEvent(new Event(CHANGED));

/** What the person is timing, if anything. */
export function useTimer(): Running | null {
  const [running, setRunning] = useState<Running | null>(null);
  const refresh = useCallback(() => {
    if (!document.hidden) void api<Running | null>("GET", "/timer").then(setRunning, () => {});
  }, []);
  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, REFRESH_EVERY);
    window.addEventListener(CHANGED, refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      window.removeEventListener(CHANGED, refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [refresh]);
  return running;
}

/** Starts timing some work. The server records whatever was being timed before. */
export async function startTimer(itemId: number) {
  await api("PUT", `/items/${itemId}/timer`, { day: today() });
  tellEveryone();
}

const minutesSince = (time: string) => Math.max(0, Math.floor((Date.now() - Date.parse(time)) / 60_000));

/** How long it has been running, such as "1:05". */
function Elapsed({ since }: { since: string }) {
  const [, redraw] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => redraw((count) => count + 1), 5_000);
    return () => clearInterval(timer);
  }, []);
  const minutes = minutesSince(since);
  return (
    <strong role="timer">
      {Math.floor(minutes / 60)}:{String(minutes % 60).padStart(2, "0")}
    </strong>
  );
}

/** Shown in the sidebar while something is being timed. */
export function RunningTimer() {
  const running = useTimer();
  const [isStopping, setStopping] = useState(false);
  if (!running) return null;
  return (
    <section className="running-timer" aria-label="Timer">
      <span className="running-dot" />
      <Elapsed since={running.started_at} />
      {running.key ? <Link href={addressOf(running.key)}>{running.key}</Link> : <span className="muted">Unavailable</span>}
      <button onClick={() => setStopping(true)}>Stop</button>
      {running.title && <div className="muted">{running.title}</div>}
      {isStopping && <StopTimer running={running} onClose={() => setStopping(false)} />}
    </section>
  );
}

/** Records the time, after the person has checked it. */
export function StopTimer({ running, onClose }: { running: Running; onClose: () => void }) {
  // Worked out once, so that it doesn't change while someone is typing.
  const [hours] = useState(() => Math.max(0.01, Math.round(((Date.now() - Date.parse(running.started_at)) / 3_600_000) * 100) / 100));
  async function finish(action: () => Promise<unknown>) {
    await action();
    tellEveryone();
    window.dispatchEvent(new Event("time-recorded"));
    onClose();
  }
  return (
    <Dialog title={running.key ? `Stop timing ${running.key}` : "Stop the timer"} onClose={onClose}>
      {running.key && (
        <Form
          submit="Record time"
          cancel="Keep timing"
          onCancel={onClose}
          onSubmit={(data) =>
            finish(() =>
              api("POST", "/timer/stop", {
                day: textFrom(data, "day"),
                hours: Number(data.get("hours")),
                note: textFrom(data, "note"),
                is_overtime: data.has("is_overtime"),
              }),
            )
          }
        >
          <div className="pair">
            <Field label="Hours" hint={hours > 24 ? "It ran for more than a day, so type how long you really worked." : undefined}>
              <input name="hours" type="number" min="0.01" max="24" step="any" required autoFocus defaultValue={hours > 24 ? "" : hours} />
            </Field>
            <Field label="Day">
              <input name="day" type="date" required defaultValue={today()} />
            </Field>
          </div>
          <Field label="Note (optional)">
            <input name="note" maxLength={500} />
          </Field>
          <label className="check">
            <input name="is_overtime" type="checkbox" /> Overtime
          </label>
        </Form>
      )}
      <ConfirmButton label="Throw this time away" question="Stop the timer without recording anything?" onConfirm={() => finish(() => api("DELETE", "/timer"))} />
    </Dialog>
  );
}
