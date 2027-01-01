// Backups on the Admin page: the nightly ones, and downloading one.

import { useCallback, useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { Field, Form, Problem, formatSize, formatTime, textFrom } from "./ui";

interface Backups {
  /** When they are made, in UTC, such as 02:00. Nothing if they are turned off. */
  time: string | null;
  kept: number;
  /** What went wrong the last time, if anything did. */
  problem: string | null;
  /** Where they are on the server. */
  folder: string;
  backups: { name: string; size: number; created_at: string; is_before_upgrade: boolean }[];
}

const twoDigits = (number: number) => String(number).padStart(2, "0");

/** The server works in UTC, and people think in their own time. */
function toLocal(time: string): string {
  const [hours, minutes] = time.split(":").map(Number);
  const moment = new Date();
  moment.setUTCHours(hours!, minutes!, 0, 0);
  return `${twoDigits(moment.getHours())}:${twoDigits(moment.getMinutes())}`;
}

function toUtc(time: string): string {
  const [hours, minutes] = time.split(":").map(Number);
  const moment = new Date();
  moment.setHours(hours!, minutes!, 0, 0);
  return moment.toISOString().slice(11, 16);
}

export function BackupSettings() {
  const [settings, setSettings] = useState<Backups | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [isOn, setIsOn] = useState(true);
  const [busy, setBusy] = useState(false);

  const reload = useCallback(async () => {
    const latest = await api<Backups>("GET", "/admin/backups");
    setSettings(latest);
    setIsOn(latest.time !== null);
  }, []);
  useEffect(() => void reload().catch((cause) => setProblem(messageOf(cause))), [reload]);

  async function backUpNow() {
    setBusy(true);
    setProblem(null);
    setNotice(null);
    try {
      await api("POST", "/admin/backups");
      setNotice("The backup is ready.");
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await reload().catch(() => {});
    setBusy(false);
  }

  return (
    <section>
      <h2>Backups</h2>
      <p>
        A backup holds everything: projects, accounts and attached files. Keep it somewhere safe and private. To load it on another server, run{" "}
        <code>project-hub restore</code>.
      </p>
      <Problem message={problem} />
      {settings?.problem && !problem && <Problem message={`The last backup couldn't be made: ${settings.problem}`} />}
      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}
      {settings && (
        <>
          <Form
            submit="Save backup settings"
            onSubmit={async (data) => {
              setNotice(null);
              const time = isOn ? toUtc(textFrom(data, "time")) : null;
              await api("PATCH", "/admin/backups", { time, kept: isOn ? Number(data.get("kept")) : settings.kept });
              await reload();
              setNotice("Saved.");
            }}
          >
            <label className="check">
              <input type="checkbox" checked={isOn} onChange={(event) => setIsOn(event.target.checked)} /> Back up every night
            </label>
            {isOn && (
              <div className="pair">
                <Field label="Time" hint="If the server is off then, it catches up when it starts.">
                  <input name="time" type="time" required defaultValue={toLocal(settings.time ?? "02:00")} />
                </Field>
                <Field label="How many to keep" hint="Each one takes about as much space as your data.">
                  <input name="kept" type="number" min="1" max="90" required defaultValue={settings.kept} />
                </Field>
              </div>
            )}
          </Form>
          <h3>On this server</h3>
          <p className="muted">
            These are in <code>{settings.folder}</code>. Backups on the same disk as your data won't help if that disk fails, so download one now and then,
            or see the install guide to keep them on another disk.
          </p>
          {settings.backups.length === 0 && <p className="muted">There are none yet.</p>}
          <ul className="settings-list" aria-label="Backups on this server">
            {settings.backups.map((backup) => (
              <li key={backup.name}>
                <span className="grow">{formatTime(backup.created_at)}</span>
                {backup.is_before_upgrade && <span className="tag">Before an upgrade</span>}
                <span className="muted">{formatSize(backup.size)}</span>
                <a className="button" href={`/api/admin/backups/${encodeURIComponent(backup.name)}`} download aria-label={`Download ${backup.name}`}>
                  Download
                </a>
              </li>
            ))}
          </ul>
        </>
      )}
      <div className="buttons">
        <button disabled={busy} onClick={backUpNow}>
          {busy ? "Backing up…" : "Back up now"}
        </button>
        <a className="button" href="/api/admin/backup" download>
          Download a new backup
        </a>
      </div>
    </section>
  );
}
