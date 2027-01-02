// Chooses anyone with an account, for things that don't belong to a project.

import { useEffect, useState } from "react";
import { type Named, api } from "./api";

export function PeoplePicker({ name, value }: { name: string; value: number }) {
  const [people, setPeople] = useState<(Named & { is_active?: boolean })[] | null>(null);
  useEffect(() => void api<typeof people>("GET", "/users").then(setPeople, () => setPeople([])), []);
  // The form must not be sent before the list is here, or it would change who was chosen.
  if (!people) return <select name={name} required />;
  return (
    <select name={name} defaultValue={value}>
      {people
        .filter((person) => person.is_active !== false || person.id === value)
        .map((person) => (
          <option key={person.id} value={person.id}>
            {person.name}
          </option>
        ))}
    </select>
  );
}
