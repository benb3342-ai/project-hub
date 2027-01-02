// A box that finds work in any project the person can change, for screens that cover several projects.

import { useEffect, useState } from "react";
import { type ItemType, type ProjectSummary, api, messageOf } from "./api";
import { TypeIcon, type TypeLook } from "./type-icons";
import { Problem } from "./ui";

export interface FoundWork extends TypeLook {
  id: number;
  key: string;
  title: string;
  project_name: string;
  state_name: string;
}

const MOST_OFFERED = 8;

export function FindWork(props: {
  label: string;
  placeholder?: string;
  projects: ProjectSummary[];
  /** The only type of work to offer. */
  type?: ItemType;
  /** The ids of work that is there already. */
  leaveOut: number[];
  onChoose: (item: FoundWork) => void;
}) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<FoundWork[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!text.trim()) {
      setFound(null);
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(async () => {
      try {
        const type = props.type ? `&type=${props.type}` : "";
        const { items } = await api<{ items: FoundWork[] }>("GET", `/search?q=${encodeURIComponent(text)}${type}`);
        if (isCurrent) setFound(items);
      } catch (cause) {
        if (isCurrent) setProblem(messageOf(cause));
      }
    }, 200);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [text, props.type]);

  const canChange = (item: FoundWork) => props.projects.some((project) => item.key.startsWith(`${project.key}-`) && project.role !== "viewer" && !project.is_archived);
  const offered = found?.filter((item) => canChange(item) && !props.leaveOut.includes(item.id)).slice(0, MOST_OFFERED);
  return (
    <div className="find-work">
      <input
        type="search"
        aria-label={props.label}
        placeholder={props.placeholder ?? "Add work: type its number or words from its title"}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <Problem message={problem} />
      {offered && (
        <ul className="rows">
          {offered.length === 0 && <li className="empty-row muted">No other work matches.</li>}
          {offered.map((item) => (
            <li key={item.id}>
              <button
                className="row quiet"
                onClick={() => {
                  props.onChoose(item);
                  setText("");
                }}
              >
                <TypeIcon {...item} />
                <span className="key">{item.key}</span>
                <span className="title">{item.title}</span>
                <span className="muted">{item.project_name}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
