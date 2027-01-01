// Shows Markdown, turning WEB-12 into a link to that work item, in any project, and [[Page title]] into a link to that page.
// People mentioned with an @ stand out too, and pictures attached to work items and pages are shown.

import { type ReactNode, isValidElement } from "react";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import type { Member } from "./api";
import { mentionPattern } from "./mentions";
import { useProject } from "./project";
import { Link, withItem } from "./router";
import { addressOf as addressOfItem } from "./ui";
import { LiveWork } from "./work-list";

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

/** Where the server shows an attached picture. Pictures anywhere else would mean contacting another website. */
const PICTURE = /^\/api\/attachments\/\d+\/picture$/;

/** Starts a new line wherever the person did, which Markdown would otherwise run together. */
function keepLineBreaks() {
  function visit(node: Node) {
    node.children?.forEach(visit);
    node.children = node.children?.flatMap((child) =>
      child.type === "text"
        ? (child.value ?? "").split("\n").flatMap((value, index): Node[] => [...(index ? [{ type: "break" }] : []), { type: "text", value }])
        : [child],
    );
  }
  return visit;
}

/** Makes each picture open at its full size when it is pressed. */
function linkPictures() {
  function visit(node: Node) {
    if (node.type === "link" || !node.children) return;
    node.children.forEach(visit);
    node.children = node.children.map((child) => (child.type === "image" && PICTURE.test(child.url ?? "") ? { type: "link", url: child.url, children: [child] } : child));
  }
  return visit;
}

/** Splits plain text wherever a link or a mention belongs. Text inside existing links and code is left alone. */
function addLinks(projectKey: string, allKeys: string[], members: Member[], addressOf: (title: string) => string | null) {
  const pattern = new RegExp(`\\[\\[([^\\]\\n]+)\\]\\]|(?<![\\p{L}\\p{N}-])(?:${allKeys.join("|")})-\\d+(?![\\p{L}\\p{N}])`, "gu");
  const person = new RegExp(members.length ? mentionPattern(members) : "(?!)", "giu");
  const link = (url: string, value: string): Node => ({ type: "link", url, children: [{ type: "text", value }] });

  function split(text: string): Node[] {
    const parts: Node[] = [];
    let end = 0;
    for (const match of text.matchAll(pattern)) {
      const title = match[1]?.trim();
      const address = title !== undefined ? addressOf(title) : match[0].startsWith(`${projectKey}-`) ? withItem(match[0]) : addressOfItem(match[0]);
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

/** How links and pictures are shown. Kept the same from one time to the next, so that nothing is drawn again needlessly. */
const COMPONENTS: Components = {
  a: ({ href = "", children }) =>
    // The address is empty when it was unsafe, such as javascript:, and has been removed.
    href === "" ? (
      <>{children}</>
    ) : href.startsWith("#") ? (
      <a href={href}>{children}</a>
    ) : href.startsWith("/") && !href.startsWith("/api/") ? (
      <Link href={href}>{children}</Link>
    ) : (
      <a href={href} target="_blank" rel="noreferrer">
        {children}
      </a>
    ),
  img: ({ src, alt }) =>
    typeof src === "string" && PICTURE.test(src) ? <img src={src} alt={alt || "Picture"} /> : <em>[picture: {alt || "no description"}]</em>,
};

/** Wiki pages can hold live lists of work too. */
const PAGE_COMPONENTS: Components = {
  ...COMPONENTS,
  pre: ({ children }) => {
    const code = isValidElement<{ className?: string; children?: ReactNode }>(children) ? children.props : {};
    return code.className === "language-work" ? <LiveWork text={String(code.children)} /> : <pre>{children}</pre>;
  },
};

export function Markdown({ text, pages, isPage }: { text: string; pages: PageSummary[]; isPage?: boolean }) {
  const { project, projects } = useProject();
  const keys = [project.key, ...projects.map((other) => other.key)];
  const addressOf = (title: string) => {
    const page = pages.find((other) => other.title.toLowerCase() === title.toLowerCase());
    return page ? `/p/${project.key}/wiki/${page.id}` : null;
  };
  return (
    <div className="prose">
      <ReactMarkdown
        remarkPlugins={[remarkGfm, addLinks(project.key, keys, project.members, addressOf) as never, linkPictures as never, keepLineBreaks as never]}
        components={isPage ? PAGE_COMPONENTS : COMPONENTS}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}

/** The start of a comment, with its simple formatting but no links or pictures. */
export function Preview({ text }: { text: string }) {
  // The server cuts long comments short, which can leave half a picture at the end.
  const whole = text.replace(/!\[[^\]]*(\]\([^)]*)?$/, "…");
  return (
    <ReactMarkdown
      remarkPlugins={[remarkGfm, keepLineBreaks as never]}
      allowedElements={["p", "br", "strong", "em", "del", "code", "ul", "ol", "li", "img"]}
      unwrapDisallowed
      components={{ img: ({ alt }) => <em>[picture: {alt || "no description"}]</em> }}
    >
      {whole}
    </ReactMarkdown>
  );
}

export function FormatHelp({ projectKey }: { projectKey: string }) {
  return (
    <details>
      <summary>How to format text</summary>
      <ul className="format-help">
        <li><code># Heading</code> and <code>## Smaller heading</code></li>
        <li><code>**bold**</code>, <code>*italic*</code> and <code>`code`</code></li>
        <li><code>- item</code> for a list, <code>1. item</code> for a numbered one, <code>- [ ] item</code> for a checklist</li>
        <li><code>[words](https://address)</code> for a link</li>
        <li><code>{projectKey}-1</code> links to a work item, and <code>[[Page title]]</code> to a wiki page</li>
        <li><code>@Someone's Name</code> tells that person they were mentioned</li>
        <li><code>| Column | Column |</code>, then <code>| --- | --- |</code> on the next line, starts a table</li>
      </ul>
    </details>
  );
}
