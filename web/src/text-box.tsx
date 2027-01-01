// The box for writing a description, a comment or a wiki page, which also takes pictures.

import { type ClipboardEvent, type DragEvent, type ReactNode, type TextareaHTMLAttributes, useEffect, useRef, useState } from "react";
import { messageOf } from "./api";
import { makeEdit } from "./formatting";
import { FormatHelp } from "./markdown";
import { MentionBox } from "./mentions";
import { useProject } from "./project";
import { Problem } from "./ui";

/** The kinds of picture the server agrees to show. */
const PICTURE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

interface Props extends TextareaHTMLAttributes<HTMLTextAreaElement> {
  /** Attaches a file to the work item or page and returns its number. Leave out where there is nothing to attach it to. */
  onAttach?: (file: File) => Promise<number>;
  /** Links to files that can't be shown as pictures, instead of refusing them. */
  takesAnyFile?: boolean;
  /** Buttons to go in a row above the box. */
  toolbar?: ReactNode;
}

export function TextBox({ onAttach, takesAnyFile, toolbar, ...props }: Props) {
  const { project } = useProject();
  const area = useRef<HTMLDivElement>(null);
  const [uploading, setUploading] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const box = () => area.current?.querySelector("textarea");

  // Stops the form being sent without a picture that is still on its way.
  useEffect(() => box()?.setCustomValidity(uploading ? "Wait for the upload to finish." : ""), [uploading]);

  async function add(files: File[]) {
    setProblem(null);
    setUploading((count) => count + 1);
    try {
      for (const file of files) {
        const isPicture = PICTURE_TYPES.includes(file.type);
        if (!isPicture && !takesAnyFile) {
          throw new Error(`${file.name} can't be shown here. Use a PNG, JPEG, GIF or WebP picture, or attach it under Files.`);
        }
        const named = withUsefulName(file);
        const id = await onAttach!(named);
        const name = named.name.replace(/[[\]\\]/g, " ");
        insert(isPicture ? `![${name.replace(/\.\w+$/, "")}](/api/attachments/${id}/picture)` : `[${name}](/api/attachments/${id})`);
      }
    } catch (cause) {
      setProblem(messageOf(cause));
    } finally {
      setUploading((count) => count - 1);
    }
  }

  /** Puts a picture or link on a line of its own, where the person is typing. */
  function insert(added: string) {
    const element = box();
    if (!element) return;
    const place = element.selectionEnd;
    const before = /(^|\n)$/.test(element.value.slice(0, place)) ? "" : "\n";
    const text = `${before}${added}\n`;
    makeEdit(element, { start: place, end: place, text, selectStart: place + text.length, selectEnd: place + text.length });
  }

  function paste(event: ClipboardEvent) {
    const files = [...event.clipboardData.files];
    // Word and Excel copy a picture of the text along with the text itself, which is what people want.
    if (files.length === 0 || event.clipboardData.getData("text/plain")) return;
    event.preventDefault();
    void add(files);
  }

  function drop(event: DragEvent) {
    const files = [...event.dataTransfer.files];
    if (files.length === 0) return;
    event.preventDefault();
    void add(files);
  }

  if (!onAttach) {
    return (
      <div className="text-box">
        <MentionBox {...props} />
        <FormatHelp projectKey={project.key} />
      </div>
    );
  }

  const tools = (
    <div className="text-box-tools">
      {toolbar}
      <label className="file-button">
        {takesAnyFile ? "Add pictures or files" : "Add picture"}
        <input
          type="file"
          multiple
          accept={takesAnyFile ? undefined : PICTURE_TYPES.join(",")}
          onChange={(event) => {
            const files = [...(event.target.files ?? [])];
            event.target.value = "";
            box()?.focus();
            void add(files);
          }}
        />
      </label>
      <span className="muted" role="status">
        {uploading ? (takesAnyFile ? "Adding…" : "Adding picture…") : "or paste a screenshot"}
      </span>
    </div>
  );

  return (
    <div className="text-box" ref={area}>
      {toolbar && tools}
      <MentionBox {...props} onPaste={paste} onDrop={drop} onDragOver={(event) => event.dataTransfer.types.includes("Files") && event.preventDefault()} />
      {!toolbar && tools}
      <Problem message={problem} />
      <FormatHelp projectKey={project.key} />
    </div>
  );
}

/** Browsers call every pasted screenshot image.png, which says nothing in a list of files. */
function withUsefulName(file: File): File {
  if (file.name !== "image.png") return file;
  const now = new Date();
  const time = new Date(now.getTime() - now.getTimezoneOffset() * 60_000).toISOString().slice(0, 19).replace("T", " ").replaceAll(":", ".");
  return new File([file], `Screenshot ${time}.png`, { type: file.type });
}
