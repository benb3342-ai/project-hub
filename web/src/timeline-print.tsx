// The timeline drawn to fit on paper, to print, save as a PDF or save as a picture.

import { useEffect, useRef, useState } from "react";
import { type Comparison, api, messageOf, saveFile } from "./api";
import { useComparison } from "./baselines";
import { addDays, dayNumber, fromNumber, weekday } from "./days";
import { useProject } from "./project";
import { Link } from "./router";
import { type Row, type TimelineData, buildRows } from "./timeline-rows";
import { Problem, formatDate, formatShortDate, today } from "./ui";

/** The shape of a sheet of A4 on its side, less its margins. Every measurement here is out of this width. */
const SHEET = { width: 1400, height: 940 };
const NAMES = 320;
const TITLE = 62;
const DATES = 26;
const ROW = 26;
const KEY = 34;

/** A saved picture can't use the page's styles, and paper is always light, so the colours are set here. */
const COLOURS = {
  ink: "#1d2221",
  muted: "#626a68",
  line: "#e2e4e2",
  bar: "#2f6b5e",
  finished: "#a4bfb9",
  critical: "#c97a10",
  summary: "#626a68",
  planned: "#9ba3a1",
  today: "#b3261e",
  milestone: "#7a4fc0",
  reached: "#2e7d46",
};
const FONT = 'Inter, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif';

const canvas = document.createElement("canvas").getContext("2d")!;

function widthOf(text: string, size: number): number {
  canvas.font = `${size}px ${FONT}`;
  return canvas.measureText(text).width;
}

/** Cuts text short so that it fits. */
function fit(text: string, size: number, width: number): string {
  if (widthOf(text, size) <= width) return text;
  let length = text.length;
  while (length > 0 && widthOf(`${text.slice(0, length)}…`, size) > width) length--;
  return `${text.slice(0, length).trimEnd()}…`;
}

export function PrintTimeline() {
  const { project, items, stateOf } = useProject();
  const [data, setData] = useState<TimelineData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [isCriticalShown, setCriticalShown] = useState(false);
  const [baselineId, setBaselineId] = useState<number | null>(null);
  const comparison = useComparison(baselineId, setProblem);
  const picture = useRef<HTMLDivElement>(null);
  useEffect(() => void api<TimelineData>("GET", `/projects/${project.id}/timeline`).then(setData, (cause) => setProblem(messageOf(cause))), [project.id, items]);

  // Browsers suggest the page's title as the name of the PDF.
  const title = `${project.name} timeline`;
  useEffect(() => {
    const before = document.title;
    document.title = title;
    return () => void (document.title = before);
  }, [title]);

  if (!data) return <Problem message={problem} />;
  const rows = buildRows(items);
  const plan: Plan = {
    title,
    data,
    rows,
    comparison,
    baselineName: comparison ? (data.baselines.find((baseline) => baseline.id === baselineId)?.name ?? null) : null,
    isCriticalShown,
    isFinished: (row) => ["done", "cancelled"].includes(stateOf(row.item)?.category ?? ""),
    scale: scaleFor(rows, data, comparison),
  };
  const lanes = lanesFor(plan);
  const perPage = Math.floor((SHEET.height - TITLE - DATES - KEY - lanes.length * ROW) / ROW);
  const pages = Array.from({ length: Math.max(1, Math.ceil(rows.length / perPage)) }, (_, page) => rows.slice(page * perPage, (page + 1) * perPage));
  const isEmpty = rows.length === 0 && data.milestones.length === 0;

  return (
    <div className="page">
      <div className="document-choices">
        <p>
          <Link href={`/p/${project.key}/timeline`}>Back to the timeline</Link>
        </p>
        {isEmpty ? (
          <p className="muted">Nothing has dates yet, so there is no timeline to print.</p>
        ) : (
          <>
            <div className="checks">
              <label>
                <input type="checkbox" checked={isCriticalShown} onChange={(event) => setCriticalShown(event.target.checked)} /> Critical path
              </label>
              {data.baselines.length > 0 && (
                <label>
                  Compare with{" "}
                  <select value={baselineId ?? ""} onChange={(event) => setBaselineId(Number(event.target.value) || null)}>
                    <option value="">Nothing</option>
                    {data.baselines.map((baseline) => (
                      <option key={baseline.id} value={baseline.id}>
                        {baseline.name}
                      </option>
                    ))}
                  </select>
                </label>
              )}
            </div>
            <div className="buttons">
              <button className="primary" onClick={() => window.print()}>
                Print or save as PDF
              </button>
              <button
                onClick={() => {
                  setProblem(null);
                  savePicture(picture.current!.querySelector("svg")!, `${title} ${today()}.png`).catch((cause) => setProblem(messageOf(cause)));
                }}
              >
                Save as a picture
              </button>
              <span className="muted">To get a PDF, choose “Save as PDF” as the printer.</span>
            </div>
            {pages.length > 1 && (
              <p className="muted">
                It prints on {pages.length} pages. Lines between work on different pages are left out. A picture has everything on one sheet.
              </p>
            )}
            <Problem message={problem} />
          </>
        )}
      </div>
      {!isEmpty && (
        <>
          {pages.map((shown, index) => (
            <div key={index} className="sheet">
              <Sheet plan={plan} rows={shown} lanes={lanes} page={pages.length > 1 ? `Page ${index + 1} of ${pages.length}` : ""} />
            </div>
          ))}
          <div hidden ref={picture}>
            <Sheet plan={plan} rows={rows} lanes={lanes} page="" margin={24} />
          </div>
        </>
      )}
    </div>
  );
}

interface Plan {
  title: string;
  data: TimelineData;
  rows: Row[];
  comparison: Comparison | null;
  baselineName: string | null;
  isCriticalShown: boolean;
  isFinished: (row: Row) => boolean;
  scale: Scale;
}

interface Scale {
  first: number;
  /** One more than the last day. */
  end: number;
  dayWidth: number;
}

/** Fits every date across the sheet, in whole weeks. */
function scaleFor(rows: Row[], data: TimelineData, comparison: Comparison | null): Scale {
  const dates = [
    ...rows.flatMap((row) => [row.start, row.end]),
    ...data.milestones.map((milestone) => milestone.date),
    ...(comparison?.items.flatMap((saved) => (saved.item_id === null ? [] : [saved.start_date, saved.due_date])) ?? []),
  ].map(dayNumber);
  const earliest = Math.min(...dates);
  const first = earliest - weekday(earliest);
  const end = first + Math.ceil((Math.max(...dates) + 2 - first) / 7) * 7;
  return { first, end, dayWidth: (SHEET.width - NAMES) / (end - first) };
}

const placeOf = (day: string, { first, dayWidth }: Scale) => NAMES + (dayNumber(day) - first) * dayWidth;

interface Label {
  name: string;
  x: number;
  textX: number;
  isBefore: boolean;
  isReached: boolean;
}

/** Puts the milestones on as few lines as will hold them without their names overlapping. */
function lanesFor({ data, scale }: Plan): Label[][] {
  const lanes: { labels: Label[]; end: number }[] = [];
  for (const milestone of data.milestones) {
    const x = placeOf(milestone.date, scale) + scale.dayWidth / 2;
    const name = fit(`${milestone.name}, ${formatShortDate(milestone.date)}`, 12, 300);
    const width = widthOf(name, 12);
    // Near the right-hand edge, the name goes on the other side.
    const isBefore = x + 12 + width > SHEET.width;
    const label = { name, x, textX: isBefore ? x - 12 : x + 12, isBefore, isReached: milestone.is_reached };
    const start = isBefore ? x - 12 - width : x - 8;
    let lane = lanes.find((option) => option.end < start);
    if (!lane) lanes.push((lane = { labels: [], end: 0 }));
    lane.labels.push(label);
    lane.end = (isBefore ? x + 8 : x + 12 + width) + 8;
  }
  return lanes.map((lane) => lane.labels);
}

const SHORT_MONTH = new Intl.DateTimeFormat("en-GB", { month: "short", year: "numeric", timeZone: "UTC" });

/** The days to write along the top: every week if there is room, then every month, then fewer. */
function marksFor({ first, end, dayWidth }: Scale): { day: number; name: string }[] {
  const days = Array.from({ length: end - first }, (_, index) => first + index);
  if (dayWidth * 7 >= 48) return days.filter((day) => weekday(day) === 0).map((day) => ({ day, name: formatShortDate(fromNumber(day)) }));
  const months = days.filter((day) => fromNumber(day).endsWith("-01"));
  const room = Math.ceil(70 / (dayWidth * 30));
  // Steps that divide a year keep the same months from one year to the next.
  const every = [1, 2, 3, 6, 12].find((step) => step >= room) ?? 12 * Math.ceil(room / 12);
  const monthNumber = (day: string) => Number(day.slice(0, 4)) * 12 + Number(day.slice(5, 7)) - 1;
  return months.filter((day) => monthNumber(fromNumber(day)) % every === 0).map((day) => ({ day, name: SHORT_MONTH.format(new Date(fromNumber(day))) }));
}

/** Paper has margins of its own, but a picture needs some space around the edge. */
function Sheet({ plan, rows, lanes, page, margin = 0 }: { plan: Plan; rows: Row[]; lanes: Label[][]; page: string; margin?: number }) {
  const { data, scale, comparison } = plan;
  const { dayWidth } = scale;
  const spare = plan.isCriticalShown ? data.critical_path.spare : null;
  const isCritical = (id: number) => (spare?.[id] ?? 1) <= 0;
  const x = (day: string) => placeOf(day, scale);
  const top = TITLE + DATES + lanes.length * ROW;
  const bottom = top + rows.length * ROW;
  const height = bottom + KEY;
  const placeIn = new Map(rows.map((row, index) => [row.item.id, { row, middle: top + (index + 0.5) * ROW }]));
  const planned = new Map(comparison?.items.map((saved) => [saved.item_id, saved]));
  const text = (size: number, fill = COLOURS.ink) => ({ fontSize: size, fill });
  const marks = marksFor(scale);
  const isTodayShown = dayNumber(today()) >= scale.first && dayNumber(today()) < scale.end;

  const key = [
    { name: "Planned", colour: COLOURS.bar },
    { name: "Finished", colour: COLOURS.finished },
    ...(spare ? [{ name: "Critical path", colour: COLOURS.critical }] : []),
    ...(plan.baselineName ? [{ name: fit(`Dates in ${plan.baselineName}`, 12, 260), colour: COLOURS.planned }] : []),
    ...(isTodayShown ? [{ name: "Today", colour: COLOURS.today }] : []),
  ];
  const keyPlaces = key.map((_, index) => key.slice(0, index).reduce((sum, entry) => sum + widthOf(entry.name, 12) + 46, 0));

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox={`${-margin} ${-margin} ${SHEET.width + 2 * margin} ${height + 2 * margin}`}
      width={SHEET.width + 2 * margin}
      height={height + 2 * margin}
      fontFamily={FONT}
      role="img"
      aria-label={plan.title}
    >
      <rect x={-margin} y={-margin} width={SHEET.width + 2 * margin} height={height + 2 * margin} fill="#ffffff" />
      <text x={0} y={22} {...text(20)} fontWeight={600}>
        {fit(plan.title, 20, 1100)}
      </text>
      <text x={0} y={42} {...text(12, COLOURS.muted)}>
        As planned on {formatDate(today())}
      </text>
      <text x={SHEET.width} y={22} {...text(12, COLOURS.muted)} textAnchor="end">
        {page}
      </text>

      {marks.map(({ day, name }) => {
        const left = NAMES + (day - scale.first) * dayWidth;
        return (
          <g key={day}>
            <line x1={left} x2={left} y1={TITLE} y2={bottom} stroke={COLOURS.line} />
            {left + 4 + widthOf(name, 11) <= SHEET.width && (
              <text x={left + 4} y={TITLE + 16} {...text(11, COLOURS.muted)}>
                {name}
              </text>
            )}
          </g>
        );
      })}
      {Array.from({ length: rows.length + lanes.length + 1 }, (_, index) => TITLE + DATES + index * ROW).map((y) => (
        <line key={y} x1={0} x2={SHEET.width} y1={y} y2={y} stroke={COLOURS.line} />
      ))}
      {isTodayShown && <line x1={x(today())} x2={x(today())} y1={TITLE + DATES} y2={bottom} stroke={COLOURS.today} strokeWidth={1.5} />}

      {lanes.map((labels, lane) => {
        const middle = TITLE + DATES + (lane + 0.5) * ROW;
        return (
          <g key={lane}>
            {lane === 0 && (
              <text x={0} y={middle + 4} {...text(13)}>
                Milestones
              </text>
            )}
            {labels.map((label, index) => (
              <g key={index}>
                <path d={`M${label.x} ${middle - 7}l7 7l-7 7l-7 -7z`} fill={label.isReached ? COLOURS.reached : COLOURS.milestone} />
                <text x={label.textX} y={middle + 4} {...text(12)} textAnchor={label.isBefore ? "end" : "start"}>
                  {label.name}
                </text>
              </g>
            ))}
          </g>
        );
      })}

      {data.dependencies.map(({ item_id, waits_for_id }) => {
        const [to, from] = [placeIn.get(item_id), placeIn.get(waits_for_id)];
        if (!to || !from) return null;
        const [startX, endX] = [x(from.row.end) + dayWidth, x(to.row.start)];
        const between = to.middle + (to.middle > from.middle ? -ROW / 2 : ROW / 2);
        const turn = startX + 5;
        const path =
          endX - turn >= 5
            ? `M${startX} ${from.middle}H${turn}V${to.middle}H${endX - 4}`
            : `M${startX} ${from.middle}H${turn}V${between}H${endX - 9}V${to.middle}H${endX - 4}`;
        const colour = isCritical(item_id) && isCritical(waits_for_id) ? COLOURS.critical : COLOURS.planned;
        return (
          <g key={`${waits_for_id} ${item_id}`}>
            <path d={path} fill="none" stroke={colour} strokeWidth={1.2} />
            <path d={`M${endX - 5} ${to.middle - 3.5}L${endX} ${to.middle}L${endX - 5} ${to.middle + 3.5}z`} fill={colour} />
          </g>
        );
      })}

      {rows.map((row) => {
        const { middle } = placeIn.get(row.item.id)!;
        const saved = planned.get(row.item.id);
        const [left, right] = [x(row.start), x(addDays(row.end, 1))];
        const width = Math.max(right - left, 2);
        const colour = plan.isFinished(row) ? COLOURS.finished : isCritical(row.item.id) ? COLOURS.critical : COLOURS.bar;
        const indent = Math.min(row.depth, 6) * 14;
        return (
          <g key={row.item.id}>
            <text x={indent} y={middle + 4} {...text(13)} fontWeight={row.isSummary ? 600 : 400}>
              {fit(row.item.title, 13, NAMES - indent - 20)}
            </text>
            {row.isSummary ? (
              <rect x={left} y={middle - 3} width={width} height={6} rx={1} fill={COLOURS.summary} />
            ) : (
              <rect x={left} y={middle - 8} width={width} height={saved ? 12 : 16} rx={3} fill={colour} />
            )}
            {saved && <rect x={x(saved.start_date)} y={middle + 6} width={x(addDays(saved.due_date, 1)) - x(saved.start_date)} height={4} rx={1} fill={COLOURS.planned} />}
          </g>
        );
      })}

      {key.map(({ name, colour }, index) => (
        <g key={name} transform={`translate(${keyPlaces[index]} ${bottom + 14})`}>
          <rect width={16} height={10} rx={2} fill={colour} />
          <text x={22} y={9} {...text(12)}>
            {name}
          </text>
        </g>
      ))}
    </svg>
  );
}

/** The most pixels along one side that every browser can draw. */
const MOST_PIXELS = 16_000;

async function savePicture(drawing: SVGSVGElement, name: string) {
  const [width, height] = [drawing.width.baseVal.value, drawing.height.baseVal.value];
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(new XMLSerializer().serializeToString(drawing))}`;
  await image.decode();
  // Twice the size looks sharp on a slide.
  const scale = Math.min(2, MOST_PIXELS / height);
  const sheet = document.createElement("canvas");
  [sheet.width, sheet.height] = [Math.round(width * scale), Math.round(height * scale)];
  sheet.getContext("2d")!.drawImage(image, 0, 0, sheet.width, sheet.height);
  // `toBlob` would do this in one step, but Chrome sometimes never answers it.
  const [, base64] = sheet.toDataURL("image/png").split(",");
  if (!base64) throw new Error("This browser couldn't make the picture. Print it instead.");
  const bytes = Uint8Array.from(atob(base64), (letter) => letter.charCodeAt(0));
  saveFile(new Blob([bytes], { type: "image/png" }), name);
}
