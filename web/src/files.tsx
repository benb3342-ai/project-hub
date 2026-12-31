// Files attached to work items and wiki pages.

import { type Attachment, api } from "./api";
import { useProject } from "./project";
import { ConfirmButton, formatSize } from "./ui";

const MAX_SIZE = 50 * 1024 * 1024;

/** Attaches a file to the work item or page at an address, such as /pages/4, and returns the file's number. */
export async function attachTo(holder: string, file: File): Promise<number> {
  if (file.size > MAX_SIZE) throw new Error(`${file.name} is over the 50 MB limit.`);
  const { id } = await api<{ id: number }>("POST", `${holder}/attachments?name=${encodeURIComponent(file.name)}`, file);
  return id;
}

export function FileList(props: {
  files: Attachment[];
  /** What else to know before deleting a file, such as where it is shown. */
  warningFor: (file: Attachment) => string;
  onDelete: (file: Attachment) => Promise<unknown>;
}) {
  const { account, canEdit, isAdmin } = useProject();
  return (
    <ul className="files">
      {props.files.map((file) => (
        <li key={file.id}>
          <a href={`/api/attachments/${file.id}`}>{file.name}</a>
          <span className="muted">
            {formatSize(file.size)}, {file.user_name}
          </span>
          {canEdit && (isAdmin || file.user_id === account.id) && (
            <ConfirmButton
              label="Delete file"
              question={`Delete ${file.name}? ${props.warningFor(file)} This can't be undone.`}
              onConfirm={() => props.onDelete(file)}
            />
          )}
        </li>
      ))}
    </ul>
  );
}
