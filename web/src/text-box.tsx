// The box for writing a description or a comment, which also takes pictures.

import { type ClipboardEvent, type DragEvent, type TextareaHTMLAttributes, useEffect, useRef, useState } from "react";
import { messageOf } from "./api";
import { FormatHelp } from "./markdown";
import { MentionBox } from "./mentions";
import { useProject } from "./project";
import { Problem } from "./ui";

/** The kinds of picture the server agrees to show. */
const PICTURE_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

interface Props extends TextareaHTMLAttributes<HTMLTextAreaElement> {
  /** Attaches a file to the work item and returns its number. */
  onAttach: (file: File) => Promise<number>;
}

export function TextBox({ onAttach, ...props }: Props) {
  const { project } = useProject();
  const area = useRef<HTMLDivElement>(null);
  const [uploading, setUploading] = useState(0);
  const [problem, setProblem] = useState<string | null>(null);
  const box = () => area.current?.querySelector("textarea");

  // Stops the form being sent without a picture that is still on its way.
  useEffect(() => box()?.setCustomValidity(uploading ? "Wait for the picture to finish uploading." : ""), [uploading]);

  async function add(files: File[]) {
    setProblem(null);
    setUploading((count) => count + 1);
    try {
      for (const file of files) {
        if (!PICTURE_TYPES.includes(file.type)) {
          throw new Error(`${file.name} can't be shown here. Use a PNG, JPEG, GIF or WebP picture, or attach it under Files.`);
        }
        const named = withUsefulName(file);
        const id = await onAttach(named);
        insert(`![${named.name.replace(/\.\w+$/, "").replace(/[[\]\\]/g, " ")}](/api/attachments/${id}/picture)`);
      }
    } catch (cause) {
      setProblem(messageOf(cause));
    } finally {
      setUploading((count) => count - 1);
    }
  }

  /** Puts a picture on a line of its own, where the person is typing. */
  function insert(picture: string) {
    const element = box();
    if (!element) return;
    const place = element.selectionEnd;
    const before = /(^|\n)$/.test(element.value.slice(0, place)) ? "" : "\n";
    element.setRangeText(`${before}${picture}\n`, place, place, "end");
    // Lets whoever is listening for changes know, as if it had been typed.
    element.dispatchEvent(new Event("input", { bubbles: true }));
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

  return (
    <div className="text-box" ref={area}>
      <MentionBox {...props} onPaste={paste} onDrop={drop} onDragOver={(event) => event.dataTransfer.types.includes("Files") && event.preventDefault()} />
      <div className="text-box-tools">
        <label className="file-button">
          Add picture
          <input
            type="file"
            multiple
            accept={PICTURE_TYPES.join(",")}
            onChange={(event) => {
              const files = [...(event.target.files ?? [])];
              event.target.value = "";
              void add(files);
            }}
          />
        </label>
        <span className="muted" role="status">
          {uploading ? "Adding picture…" : "or paste a screenshot"}
        </span>
      </div>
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
