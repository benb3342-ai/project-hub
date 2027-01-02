// Work that only some people can see, and voting for work.

import { useEffect, useState } from "react";
import type { FullItem, ItemChanges } from "./api";
import { api } from "./api";
import { useProject } from "./project";
import { Popover } from "./ui";

/** Marks private work wherever it is listed. */
export function Lock() {
  return (
    <svg className="lock" viewBox="0 0 16 16" role="img" aria-label="Private">
      <title>Private: only some people can see this</title>
      <path fillRule="evenodd" d="M4 7V5a4 4 0 0 1 8 0v2h1v8H3V7zm1.700 0h4.600V5a2.300 2.300 0 0 0-4.600 0zM7.200 9.500v3h1.600v-3z" />
    </svg>
  );
}

/** Says who can see a work item, and changes it. */
export function WhoSees({ item, save }: { item: FullItem; save: (changes: ItemChanges) => void }) {
  const { project, canEdit } = useProject();
  // Kept here too, so that ticks show at once rather than when they have been saved.
  const [chosen, setChosen] = useState({ is_private: item.is_private, reader_ids: item.reader_ids });
  const saved = `${item.is_private} ${item.reader_ids.join()}`;
  useEffect(() => setChosen({ is_private: item.is_private, reader_ids: item.reader_ids }), [saved]);
  function choose(changes: { is_private?: boolean; reader_ids?: number[] }) {
    setChosen({ ...chosen, ...changes });
    save(changes);
  }
  const { is_private, reader_ids } = chosen;
  const working = [item.assignee_id, ...item.helper_ids];
  const shared = project.members.filter((member) => item.reader_ids.includes(member.id) && !working.includes(member.id));
  const others = project.members.filter((member) => !working.includes(member.id) && member.role !== "admin");
  if (!item.is_private && !canEdit) return null;
  return (
    <div className="property helpers" role="group" aria-label="Who can see this">
      <span>Who can see this</span>
      <div>
        <span>
          {item.is_private ? (
            <>
              <Lock /> Private{shared.length > 0 && `, shared with ${shared.map((member) => member.name).join(", ")}`}
            </>
          ) : (
            "Everyone in the project"
          )}
        </span>
        {canEdit && (
          <Popover label="Change">
            {() => (
              <div className="checks who-sees">
                <label className="check">
                  <input type="checkbox" checked={is_private} onChange={(event) => choose({ is_private: event.target.checked })} />
                  Keep this private
                </label>
                <small className="muted">
                  Only whoever created it, the people working on it, project admins and administrators can see private work, as well as anyone you tick here. It doesn't change
                  who can see what is already inside it.
                </small>
                {is_private && others.length > 0 && (
                  <>
                    <strong>Also share it with</strong>
                    {others.map((member) => (
                      <label key={member.id} className="check">
                        <input
                          type="checkbox"
                          checked={reader_ids.includes(member.id)}
                          onChange={(event) =>
                            choose({ reader_ids: event.target.checked ? [...reader_ids, member.id] : reader_ids.filter((id) => id !== member.id) })
                          }
                        />
                        {member.name}
                      </label>
                    ))}
                  </>
                )}
              </div>
            )}
          </Popover>
        )}
      </div>
    </div>
  );
}

/** Adds or takes back one person's vote. Viewers can vote too. */
export function VoteButton({ item, attempt }: { item: FullItem; attempt: (action: () => Promise<unknown>) => Promise<void> }) {
  const { account } = useProject();
  const hasVoted = item.voters.some((voter) => voter.id === account.id);
  const names = item.voters.map((voter) => voter.name).join(", ");
  const count = item.voters.length > 0 ? ` (${item.voters.length})` : "";
  return (
    <button
      aria-pressed={hasVoted}
      className={hasVoted ? "vote voted" : "vote"}
      aria-label={`▲ ${hasVoted ? "Voted" : "Vote"}${count}`}
      title={names ? `Voted for by ${names}` : "Nobody has voted for this yet"}
      onClick={() => attempt(() => api(hasVoted ? "DELETE" : "PUT", `/items/${item.id}/vote`))}
    >
      ▲<span className="not-phone"> {hasVoted ? "Voted" : "Vote"}</span>
      {count}
    </button>
  );
}
