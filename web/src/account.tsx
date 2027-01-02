import { useState } from "react";
import { SignIns, Tokens } from "./access";
import { type Account as AccountDetails, api } from "./api";
import { EmailChoice } from "./mail";
import { TwoStep } from "./two-step";
import { Field, Form, textFrom } from "./ui";

export function Account({ account, onChanged }: { account: AccountDetails; onChanged: () => Promise<void> }) {
  const [saved, setSaved] = useState(false);

  async function changePassword(data: FormData) {
    setSaved(false);
    await api("POST", "/me/password", { current: textFrom(data, "current"), new: textFrom(data, "new") });
    setSaved(true);
  }

  return (
    <div className="page narrow">
      <h1>{account.name}</h1>
      <p className="muted">{account.email}</p>
      {account.is_from_directory && <p>You sign in with your company account, so change its password where your company keeps it.</p>}
      {account.is_password_here && (
        <>
          <h2>Change your password</h2>
          <Form submit="Change password" onSubmit={changePassword} clearAfter>
            <input type="hidden" name="username" autoComplete="username" value={account.email} readOnly />
            <Field label="Current password">
              <input name="current" type="password" required autoComplete="current-password" />
            </Field>
            <Field label="New password" hint="At least 10 characters. Your other devices will be signed out.">
              <input name="new" type="password" required minLength={10} autoComplete="new-password" />
            </Field>
          </Form>
          {saved && <p role="status">Your password has been changed.</p>}
        </>
      )}
      {account.is_mail_on && <EmailChoice account={account} onChanged={onChanged} />}
      <TwoStep account={account} onChanged={onChanged} />
      <SignIns />
      <Tokens />
    </div>
  );
}
