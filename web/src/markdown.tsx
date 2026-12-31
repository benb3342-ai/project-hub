// Shows Markdown, turning WEB-12 into a link to that work item and [[Page title]] into a link to that page.
// People mentioned with an @ stand out too.

import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Member } from "./api";
import { mentionPattern } from "./mentions";
import { useProject } from "./project";
import { Link, withItem } from "./router";

export interface PageSummary {
  id: number;
  parent_id: number | null;
  title: string;
  updated_at: string;
}

/** The parts of a parsed Markdown document that we look at. */
interface Node {
  type: string;
  value?: string;
  url?: string;
  children?: Node[];
  data?: object;
}

/** Splits plain text wherever a link or a mention belongs. Text inside existing links and code is left alone. */
function addLinks(projectKey: string, members: Member[], addressOf: (title: string) => string | null) {
  const pattern = new RegExp(`\\[\\[([^\\]\\n]+)\\]\\]|(?<![\\p{L}\\p{N}-])${projectKey}-\\d+(?![\\p{L}\\p{N}])`, "gu");
  const person = new RegExp(members.length ? mentionPattern(members) : "(?!)", "giu");
  const link = (url: string, value: string): Node => ({ type: "link", url, children: [{ type: "text", value }] });

  function split(text: string): Node[] {
    const parts: Node[] = [];
    let end = 0;
    for (const match of text.matchAll(pattern)) {
      const title = match[1]?.trim();
      const address = title === undefined ? withItem(match[0]) : addressOf(title);
      if (!address) continue;
      if (match.index > end) parts.push({ type: "text", value: text.slice(end, match.index) });
      parts.push(link(address, title ?? match[0]));
      end = match.index + match[0].length;
    }
    if (end < text.length) parts.push({ type: "text", value: text.slice(end) });
    return parts;
  }

  function splitMentions(text: string): Node[] {
    const parts: Node[] = [];
    let end = 0;
    for (const match of text.matchAll(person)) {
      parts.push({ type: "text", value: text.slice(end, match.index) });
      const look = { hName: "span", hProperties: { className: "mention" } };
      parts.push({ type: "emphasis", data: look, children: [{ type: "text", value: match[0] }] });
      end = match.index + match[0].length;
    }
    return [...parts, { type: "text", value: text.slice(end) }];
  }

  function visit(node: Node) {
    if (node.type === "link" || !node.children) return;
    node.children.forEach(visit);
    node.children = node.children.flatMap((child) => (child.type === "text" ? split(child.value ?? "") : [child]));
    node.children = node.children.flatMap((child) => (child.type === "text" ? splitMentions(child.value ?? "") : [child]));
  }
  return () => visit;
}

export function Markdown({ text, pages }: { text: string; pages: PageSummary[] }) {
  const { project } = useProject();
  const addressOf = (title: string) => {
    const page = pages.find((other) => other.title.toLowerCase() === title.toLowerCase());
    return page ? `/p/${project.key}/wiki/${page.id}` : null;
  };
  return (
    <div className="prose">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, addLinks(project.key, project.members, addressOf) as never]}
        components={{
          a: ({ href = "", children }) =>
            // The address is empty when it was unsafe, such as javascript:, and has been removed.
            href === "" ? (
              <>{children}</>
            ) : href.startsWith("/") ? (
              <Link href={href}>{children}</Link>
            ) : (
              <a href={href} target="_blank" rel="noreferrer">
                {children}
              </a>
            ),
          // Pictures would have to come from another website, which Project Hub never contacts.
          img: ({ alt }) => <em>[picture: {alt || "no description"}]</em>,
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
