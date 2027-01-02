// Comments on work items, with replies and reactions. Wiki pages show theirs with `CommentView` too.

import { useState } from "react";
import { type Comment, type FullItem, api, messageOf } from "./api";
import { Markdown, type PageSummary } from "./markdown";
import { useProject } from "./project";
import { TextBox } from "./text-box";
import { Avatar, ConfirmButton, Form, Popover, Problem, formatTime, textFrom } from "./ui";

/** comments.rs on the server has the same list. */
const EMOJI = [
  ["👍", "Thumbs up"],
  ["❤️", "Heart"],
  ["🎉", "Celebrate"],
  ["😄", "Smile"],
  ["👀", "Looking at it"],
  ["✅", "Done"],
] as const;

export function ItemComments(props: {
  item: FullItem;
  pages: PageSummary[];
  onAttach: (file: File) => Promise<number>;
  onChanged: () => Promise<void>;
}) {
  const { item, pages, onAttach, onChanged } = props;
  const { account, canEdit, isAdmin } = useProject();
  const [replyingTo, setReplyingTo] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  async function attempt(action: () => Promise<unknown>) {
    setProblem(null);
    try {
      await action();
    } catch (cause) {
      setProblem(messageOf(cause));
    }
    await onChanged().catch(() => {});
  }

  const view = (comment: Comment) => (
    <CommentView
      key={comment.id}
      comment={comment}
      canChange={canEdit && comment.user_id === account.id}
      canDelete={canEdit && (isAdmin || comment.user_id === account.id)}
      pages={pages}
      onAttach={onAttach}
      onSave={async (body) => {
        await api("PATCH", `/comments/${comment.id}`, { body });
        await onChanged();
      }}
      onReact={(emoji, is_on) => attempt(() => api("POST", `/comments/${comment.id}/reactions`, { emoji, is_on }))}
      onReply={canEdit && comment.parent_id === null ? () => setReplyingTo(comment.id) : undefined}
      onDelete={() => attempt(() => api("DELETE", `/comments/${comment.id}`))}
    />
  );

  async function add(body: string, parent_id: number | null) {
    await api("POST", `/items/${item.id}/comments`, { body, parent_id });
    await onChanged();
  }

  return (
    <>
      <Problem message={problem} />
      {item.comments
        .filter((comment) => comment.parent_id === null)
        .map((comment) => {
          const replies = item.comments.filter((reply) => reply.parent_id === comment.id);
          return (
            <div key={comment.id}>
              {view(comment)}
              {(replies.length > 0 || replyingTo === comment.id) && (
                <div className="replies" role="group" aria-label={`Replies to ${comment.user_name}`}>
                  {replies.map(view)}
                  {replyingTo === comment.id && (
                    <Form
                      submit="Reply"
                      onCancel={() => setReplyingTo(null)}
                      onSubmit={async (data) => {
                        await add(textFrom(data, "body"), comment.id);
                        setReplyingTo(null);
                      }}
                    >
                      <TextBox onAttach={onAttach} name="body" required rows={2} autoFocus aria-label="Reply" />
                    </Form>
                  )}
                </div>
              )}
            </div>
          );
        })}
      {canEdit && (
        <Form submit="Comment" clearAfter onSubmit={(data) => add(textFrom(data, "body"), null)}>
          <TextBox onAttach={onAttach} name="body" required rows={3} aria-label="New comment" placeholder="Write a comment. Type @ to mention someone." />
        </Form>
      )}
    </>
  );
}

/** A comment on a work item or a wiki page. */
export function CommentView(props: {
  comment: Comment;
  canChange: boolean;
  canDelete: boolean;
  pages: PageSummary[];
  onAttach: (file: File) => Promise<number>;
  onSave: (body: string) => Promise<void>;
  onReact: (emoji: string, isOn: boolean) => Promise<void>;
  /** Only for the first comment of a thread. */
  onReply?: () => void;
  onDelete: () => Promise<void>;
}) {
  const { comment } = props;
  const { canEdit: canReact } = useProject();
  const [editing, setEditing] = useState(false);
  return (
    <article className="comment">
      <header>
        <Avatar name={comment.user_name} /> <strong>{comment.user_name}</strong>
        <span className="muted">
          {formatTime(comment.created_at)}
          {comment.edited_at && " (edited)"}
        </span>
        <span className="space" />
        {props.canChange && !editing && (
          <button className="quiet" onClick={() => setEditing(true)}>
            Edit
          </button>
        )}
        {props.canDelete && !editing && (
          <ConfirmButton
            label="Delete comment"
            question="Delete this comment? It goes to the bin for 30 days."
            onConfirm={props.onDelete}
          />
        )}
      </header>
      {editing ? (
        <Form
          submit="Save"
          onCancel={() => setEditing(false)}
          onSubmit={async (data) => {
            await props.onSave(textFrom(data, "body"));
            setEditing(false);
          }}
        >
          <TextBox onAttach={props.onAttach} name="body" required rows={3} aria-label="Edit comment" defaultValue={comment.body} />
        </Form>
      ) : (
        <Markdown text={comment.body} pages={props.pages} />
      )}
      {(canReact || comment.reactions.length > 0) && (
        <div className="reactions">
          {comment.reactions.map(({ emoji, count, names, is_mine }) => (
            <button key={emoji} title={names} aria-label={`${emoji} ${names}`} aria-pressed={is_mine} disabled={!canReact} onClick={() => props.onReact(emoji, !is_mine)}>
              {emoji} {count}
            </button>
          ))}
          {canReact && (
            <Popover label="React">
              {(close) => (
                <div className="emoji">
                  {EMOJI.map(([emoji, name]) => (
                    <button
                      key={emoji}
                      className="quiet"
                      aria-label={name}
                      title={name}
                      onClick={() => {
                        close();
                        void props.onReact(emoji, !comment.reactions.some((reaction) => reaction.emoji === emoji && reaction.is_mine));
                      }}
                    >
                      {emoji}
                    </button>
                  ))}
                </div>
              )}
            </Popover>
          )}
          {props.onReply && (
            <button className="quiet" onClick={props.onReply}>
              Reply
            </button>
          )}
        </div>
      )}
    </article>
  );
}
