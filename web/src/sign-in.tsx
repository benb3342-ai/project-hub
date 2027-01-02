import { useEffect, useState } from "react";
import { api, messageOf } from "./api";
import { Field, Form, Problem, textFrom } from "./ui";

/** Signs someone in or, on a new installation, creates the first administrator. */
export function SignIn({ onSignedIn }: { onSignedIn: () => Promise<void> }) {
  const [needsSetup, setNeedsSetup] = useState<boolean | null>(null);
  const [isDirectoryOn, setIsDirectoryOn] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** What they typed first, while their code is being asked for. */
  const [given, setGiven] = useState<{ email: string; password: string } | null>(null);

  useEffect(() => {
    api<{ needs_setup: boolean; is_directory_on: boolean }>("GET", "/status").then(
      (status) => {
        setNeedsSetup(status.needs_setup);
        setIsDirectoryOn(status.is_directory_on);
      },
      (cause) => setProblem(messageOf(cause)),
    );
  }, []);

  if (needsSetup === null) return <Problem message={problem} />;

  async function submit(data: FormData) {
    const body = { name: textFrom(data, "name"), email: textFrom(data, "email"), password: textFrom(data, "password") };
    const answer = await api<{ needs_code?: boolean }>("POST", needsSetup ? "/setup" : "/login", body);
    if (answer.needs_code) setGiven(body);
    else await onSignedIn();
  }

  if (given) {
    return (
      <div className="sign-in">
        <img src="/icon.svg" alt="" />
        <h1>Type your code</h1>
        <Form
          key="code"
          submit="Sign in"
          cancel="Back"
          onCancel={() => setGiven(null)}
          onSubmit={async (data) => {
            await api("POST", "/login", { ...given, code: textFrom(data, "code") });
            await onSignedIn();
          }}
        >
          <Field label="Code" hint="Six digits from the app on your phone, or one of your recovery codes.">
            <input name="code" required maxLength={20} autoFocus autoComplete="one-time-code" autoCapitalize="characters" spellCheck={false} />
          </Field>
        </Form>
        <p className="muted">Lost your phone and your recovery codes? An administrator can let you in.</p>
      </div>
    );
  }

  return (
    <div className="sign-in">
      <img src="/icon.svg" alt="" />
      <h1>{needsSetup ? "Set up Project Hub" : "Sign in to Project Hub"}</h1>
      {needsSetup && <p>Create the first administrator. You can add everyone else afterwards.</p>}
      <Form key={String(needsSetup)} submit={needsSetup ? "Create account" : "Sign in"} onSubmit={submit}>
        {needsSetup && (
          <Field label="Your name">
            <input name="name" required autoComplete="name" autoFocus />
          </Field>
        )}
        <Field label={isDirectoryOn ? "Email address or username" : "Email address"}>
          <input name="email" type={isDirectoryOn ? "text" : "email"} required autoComplete="username" autoCapitalize="none" autoFocus={!needsSetup} />
        </Field>
        <Field label="Password" hint={needsSetup ? "At least 10 characters." : isDirectoryOn ? "Use your company account, if you have one." : undefined}>
          <input
            name="password"
            type="password"
            required
            minLength={needsSetup ? 10 : undefined}
            autoComplete={needsSetup ? "new-password" : "current-password"}
          />
        </Field>
      </Form>
      {!needsSetup && <p className="muted">Forgotten your password? An administrator can set a new one for you.</p>}
    </div>
  );
}
