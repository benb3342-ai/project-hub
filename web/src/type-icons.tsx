// The icons for types of work: the built-in ones, and those a project can choose for its own.

import type { ReactNode } from "react";
import type { ItemType } from "./api";

export const TYPE_NAMES: Record<ItemType, string> = {
  epic: "Epic",
  feature: "Feature",
  story: "Story",
  bug: "Bug",
  task: "Task",
};

const TYPE_SHAPES: Record<ItemType, ReactNode> = {
  epic: <path d="M9 1 3 9h4l-1 6 7-9H8z" />,
  feature: <path d="m8 1 2 4.6 5 .5-3.800 3.300L12.300 14.300 8 11.700 3.700 14.300 4.800 9.400 1 6.100l5-.5z" />,
  story: <path d="M4 1h8a1 1 0 0 1 1 1v13l-5-3.500L3 15V2a1 1 0 0 1 1-1z" />,
  bug: <circle cx="8" cy="8" r="6" />,
  task: <path d="M3 1.500h10A1.500 1.500 0 0 1 14.500 3v10a1.500 1.500 0 0 1-1.500 1.500H3A1.500 1.500 0 0 1 1.500 13V3A1.500 1.500 0 0 1 3 1.500zm3.900 9.900 5-5-1.200-1.200-3.800 3.800-1.700-1.700L4 8.500z" />,
};

/** The server keeps the same lists of icons and colours, in types.rs. Holes are cut with the "evenodd" rule. */
export const ICONS: Record<string, { name: string; path: string }> = {
  warning: { name: "Warning", path: "M8 1 15.500 14.500H.5zM7.200 5.500v4.500h1.600V5.500zM7.200 11.200v1.600h1.600v-1.600z" },
  swap: { name: "Arrows both ways", path: "M10.500 1 15 4.500 10.500 8V5.500H2v-2h8.500zM5.500 8v2.500H14v2H5.500V15L1 11.500z" },
  pin: { name: "Map pin", path: "M8 1a5 5 0 0 1 5 5c0 3.500-5 9-5 9S3 9.500 3 6a5 5 0 0 1 5-5zM8 4a2 2 0 1 0 0 4 2 2 0 0 0 0-4z" },
  wrench: { name: "Spanner", path: "M14.600 4.300 12 6.900 9.100 4 11.700 1.400A4.500 4.500 0 0 0 6 7.100L1.300 11.800a2 2 0 0 0 2.900 2.900L8.900 10a4.500 4.500 0 0 0 5.700-5.700z" },
  shield: { name: "Shield", path: "M8 1 14 3v5c0 3.500-2.500 5.800-6 7-3.500-1.200-6-3.500-6-7V3z" },
  question: { name: "Question", path: "M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1zM5.200 6.200h1.700a1.100 1.100 0 1 1 1.700.9C7.600 7.700 7.200 8.200 7.200 9.300h1.600c0-.6.3-.8.9-1.200a2.700 2.700 0 1 0-4.500-1.900zM7.200 10.700v1.600h1.600v-1.600z" },
  bulb: { name: "Light bulb", path: "M8 1a5 5 0 0 1 3 9c-.5.400-.7.900-.7 1.500H5.700c0-.6-.2-1.100-.7-1.500A5 5 0 0 1 8 1zM5.700 12.500h4.600V14L9 15H7l-1.300-1z" },
  phone: { name: "Phone", path: "M4 1h2l1.200 4-1.700 1.300a9 9 0 0 0 4.200 4.200L11 8.800l4 1.200v2a3 3 0 0 1-3 3A11 11 0 0 1 1 4a3 3 0 0 1 3-3z" },
  clock: { name: "Clock", path: "M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1zM7.200 4v4.600l3.200 2 .9-1.400-2.500-1.500V4z" },
  calendar: { name: "Calendar", path: "M4 1h1.500v1.500h5V1H12v1.500h1.500a1 1 0 0 1 1 1V14a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1V3.500a1 1 0 0 1 1-1H4zM3 6.500v7h10v-7z" },
  document: { name: "Document", path: "M3 1h6.500L13 4.500V15H3zM5 7v1.300h6V7zM5 10v1.300h6V10z" },
  box: { name: "Box", path: "M1.500 2h13v3.500h-13zM2.500 6.500h11V14h-11zM6 8v1.500h4V8z" },
  truck: { name: "Lorry", path: "M1 3h8.500v2.500h3L15 8.500V12h-1.300a2 2 0 0 1-3.900 0H6.200a2 2 0 0 1-3.900 0H1z" },
  person: { name: "Person", path: "M8 1.500a3.200 3.200 0 1 1 0 6.400 3.200 3.200 0 0 1 0-6.400zM2 14.500C2 11 4.500 9 8 9s6 2 6 5.500z" },
  flask: { name: "Flask", path: "M5 1h6v1.500h-1V6l4 7.200A1.200 1.200 0 0 1 13 15H3a1.200 1.200 0 0 1-1-1.800L6 6V2.500H5z" },
  flag: { name: "Flag", path: "M3 1h1.600v1H14l-2.500 3.500L14 9H4.600v6H3z" },
  ring: { name: "Ring", path: "M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1zM8 4.500a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7z" },
  key: { name: "Key", path: "M5 4a4 4 0 0 1 3.800 2.800H15v2.700h-1.500v2h-2.500v-2H8.800A4 4 0 1 1 5 4zM5 6.700a1.300 1.300 0 1 0 0 2.600 1.300 1.300 0 0 0 0-2.600z" },
  server: { name: "Server", path: "M1.500 2h13v5h-13zM1.500 9h13v5h-13zM3.500 3.700v1.600h1.600V3.700zM3.500 10.700v1.600h1.600v-1.600z" },
  lock: { name: "Padlock", path: "M8 1a3.700 3.700 0 0 1 3.700 3.700V7H13v8H3V7h1.300V4.700A3.700 3.700 0 0 1 8 1zM8 2.700a2 2 0 0 0-2 2V7h4V4.700a2 2 0 0 0-2-2z" },
};

export const COLOURS = ["red", "amber", "green", "teal", "blue", "purple", "pink", "grey"];

/** A type of work, as lists that cover several projects are sent it. The names are empty for a built-in type. */
export interface TypeLook {
  type: ItemType;
  type_name?: string | null;
  type_icon?: string | null;
  type_colour?: string | null;
}

export function TypeIcon({ type, type_name, type_icon, type_colour }: TypeLook) {
  const name = type_name ?? TYPE_NAMES[type];
  return (
    <svg className={`type-icon ${type_colour ? `colour-${type_colour}` : type}`} viewBox="0 0 16 16" role="img" aria-label={name}>
      <title>{name}</title>
      {type_icon ? <path fillRule="evenodd" d={ICONS[type_icon]?.path} /> : TYPE_SHAPES[type]}
    </svg>
  );
}
