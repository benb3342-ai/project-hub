// People who work on something together with its assignee.

import { useEffect, useState } from "react";
import type { Item } from "./api";
import { useProject } from "./project";
import { Avatar, Popover } from "./ui";

/** How many fit on a card before the rest become a number. */
const MOST_SHOWN = 3;

/** Who is working on something: its assignee first, then any helpers. */
export function People({ item }: { item: Pick<Item, "assignee_id" | "helper_ids"> }) {
  const { members } = useProject().project;
  const people = [item.assignee_id, ...item.helper_ids].map((id) => members.find((member) => member.id === id)).filter((member) => member !== undefined);
  if (people.length === 0) return null;
  const more = people.slice(MOST_SHOWN).map((person) => person.name);
  return (
    <span className="people">
      {people.slice(0, MOST_SHOWN).map((person) => (
        <Avatar key={person.id} name={person.name} />
      ))}
      {more.length > 0 && <span title={more.join(", ")}>+{more.length}</span>}
    </span>
  );
}

/** Shows and changes the helpers of one work item. */
export function Helpers(props: { item: Item; people: { id: number; name: string }[]; canEdit: boolean; onChange: (ids: number[]) => void }) {
  const { item, onChange } = props;
  const { project } = useProject();
  // Kept here too, so that ticking several quickly doesn't wait for each one to be saved.
  const [ids, setIds] = useState(item.helper_ids);
  const saved = item.helper_ids.join();
  useEffect(() => setIds(item.helper_ids), [saved]);
  function choose(next: number[]) {
    setIds(next);
    onChange(next);
  }
  const helpers = project.members.filter((member) => ids.includes(member.id));
  const choices = props.people.filter((person) => person.id !== item.assignee_id);
  return (
    <div className="property helpers" role="group" aria-label="Helpers">
      <span>Helpers</span>
      <div>
        {helpers.map((person) => (
          <span key={person.id} className="helper">
            <Avatar name={person.name} /> {person.name}
          </span>
        ))}
        {helpers.length === 0 && <span className="muted">Nobody else</span>}
        {props.canEdit && choices.length > 0 && (
          <Popover label="Change">
            {() => (
              <div className="checks">
                {choices.map((person) => (
                  <label key={person.id} className="check">
                    <input
                      type="checkbox"
                      checked={ids.includes(person.id)}
                      onChange={(event) => choose(event.target.checked ? [...ids, person.id] : ids.filter((id) => id !== person.id))}
                    />
                    {person.name}
                  </label>
                ))}
              </div>
            )}
          </Popover>
        )}
      </div>
    </div>
  );
}
