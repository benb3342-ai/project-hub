// Turning on sign-in with a code from a phone app as well as a password.

import { useState } from "react";
import { type Account, api, saveFile } from "./api";
import { Dialog, Field, Form, textFrom } from "./ui";

interface Started {
  secret: string;
  link: string;
  /** A square code to point a phone at, as SVG. */
  picture: string;
}

type Step = "on" | "off" | "codes";

const TITLES: Record<Step, string> = { on: "Turn on two-step sign-in", off: "Turn off two-step sign-in", codes: "Get new recovery codes" };
const WORDS: Record<Step, string> = {
  on: "First, show that it's you.",
  off: "You will only need your password to sign in.",
  codes: "Your old recovery codes will stop working.",
};

export function TwoStep({ account, onChanged }: { account: Account; onChanged: () => Promise<void> }) {
  const [step, setStep] = useState<Step | null>(null);
  const [started, setStarted] = useState<Started | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);

  function close() {
    setStep(null);
    setStarted(null);
    setCodes(null);
  }

  async function confirm(data: FormData) {
    const body = { password: textFrom(data, "password") };
    if (step === "on") setStarted(await api<Started>("POST", "/me/two-step", body));
    else if (step === "codes") setCodes((await api<{ recovery_codes: string[] }>("POST", "/me/two-step/codes", body)).recovery_codes);
    else {
      await api("POST", "/me/two-step/off", body);
      await onChanged();
      close();
    }
  }

  async function check(data: FormData) {
    setCodes((await api<{ recovery_codes: string[] }>("POST", "/me/two-step/on", { code: textFrom(data, "code") })).recovery_codes);
    await onChanged();
  }

  return (
    <section>
      <h2>Two-step sign-in</h2>
      <p className="muted">
        {account.is_two_step_on
          ? "On. Signing in takes your password and a code from your phone."
          : "Keep your account safe even if someone learns your password. An app on your phone, such as Google Authenticator, Aegis or 1Password, shows a new code every 30 seconds. It works with no internet connection."}
      </p>
      {account.is_two_step_on ? (
        <div className="buttons">
          <button onClick={() => setStep("codes")}>New recovery codes</button>
          <button className="danger" onClick={() => setStep("off")}>
            Turn off
          </button>
        </div>
      ) : (
        <button onClick={() => setStep("on")}>Turn on</button>
      )}
      {step && (
        <Dialog title={codes ? "Keep these recovery codes" : TITLES[step]} onClose={close}>
          {codes ? (
            <>
              <p>If you lose your phone, each of these lets you in once. Keep them somewhere safe. They aren't shown again.</p>
              <ul className="recovery-codes">
                {codes.map((code) => (
                  <li key={code}>{code}</li>
                ))}
              </ul>
              <div className="buttons">
                <button className="primary" onClick={close}>
                  I have kept them
                </button>
                <button onClick={() => saveFile(new Blob([`Project Hub recovery codes for ${account.email}\n\n${codes.join("\n")}\n`]), "Project Hub recovery codes.txt")}>
                  Save as a file
                </button>
              </div>
            </>
          ) : started ? (
            <Form key="code" submit="Turn on" onCancel={close} onSubmit={check}>
              <p>Scan this with the app on your phone.</p>
              <img className="scan" src={`data:image/svg+xml,${encodeURIComponent(started.picture)}`} alt="Code to scan with your phone" />
              <details>
                <summary>Can't scan it?</summary>
                <p>
                  Type this key into the app: <code>{started.secret.match(/.{4}/g)?.join(" ")}</code>
                </p>
              </details>
              <Field label="Code from the app">
                <input name="code" required maxLength={10} autoFocus inputMode="numeric" autoComplete="one-time-code" />
              </Field>
            </Form>
          ) : (
            <Form key="password" submit={step === "on" ? "Next" : step === "off" ? "Turn off" : "Get new codes"} onCancel={close} onSubmit={confirm}>
              <p>{WORDS[step]}</p>
              <input type="hidden" name="username" autoComplete="username" value={account.email} readOnly />
              <Field label="Your password">
                <input name="password" type="password" required autoFocus autoComplete="current-password" />
              </Field>
            </Form>
          )}
        </Dialog>
      )}
    </section>
  );
}
