// Small line icons, drawn in the current text color. Decorative: the buttons carry the names.

interface IconProps {
  size?: number;
}

function Svg({ size = 16, children }: IconProps & { children: React.ReactNode }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

export function PlusIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M8 3v10M3 8h10" />
    </Svg>
  );
}

/** The app menu's button: three lines, as in Hangar. */
export function MenuIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 4h11M2.5 8h11M2.5 12h11" />
    </Svg>
  );
}

/**
 * The app's logo, the folded N of src-tauri/app-icon.svg without its tile, so it sits on the
 * sidebar like Hangar's H; its two tones come from styles.css (`--brand-n`, `--brand-mark`).
 */
export function AppLogo({ size = 20 }: IconProps) {
  return (
    <svg
      className="logo"
      width={size}
      height={size}
      viewBox="32 32 192 192"
      aria-hidden="true"
      focusable="false"
    >
      <path className="logo-n" d="M40 72L80 58L176 154V72L216 58V200H176L80 104V200H40Z" />
      <path className="logo-bar" d="M104 184H144V200H104Z" />
    </svg>
  );
}

export function MoreIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="3.5" cy="8" r="0.6" fill="currentColor" />
      <circle cx="8" cy="8" r="0.6" fill="currentColor" />
      <circle cx="12.5" cy="8" r="0.6" fill="currentColor" />
    </Svg>
  );
}

export function CloseIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4 4l8 8M12 4l-8 8" />
    </Svg>
  );
}

/** A bookmark: a saved search (ADR 0061); filled once the search is saved. */
export function BookmarkIcon({ filled = false, ...props }: IconProps & { filled?: boolean }) {
  return (
    <Svg {...props}>
      <path d="M4.5 2.5h7v11L8 10.8l-3.5 2.7z" fill={filled ? "currentColor" : "none"} />
    </Svg>
  );
}

export function CheckIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M3.5 8.5l3 3 6-7" />
    </Svg>
  );
}

/** A ticked box with a line beside it: the open tasks (ADR 0016). */
export function TasksIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="3" width="5" height="5" rx="1" />
      <path d="M3.3 5.6l1 1 1.6-2" />
      <path d="M9.5 5.5h4.5M2 11.5h5M9.5 11.5h4.5" />
    </Svg>
  );
}

export function BackIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M10 3L5 8l5 5" />
    </Svg>
  );
}

export function SearchIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="7" cy="7" r="4.25" />
      <path d="M10.2 10.2L13.5 13.5" />
    </Svg>
  );
}

export function TableIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2 3h12v10H2zM2 6.5h12M6 6.5V13M10 6.5V13" />
    </Svg>
  );
}

export function BulletIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="3" cy="4.5" r="0.7" fill="currentColor" />
      <circle cx="3" cy="11.5" r="0.7" fill="currentColor" />
      <path d="M6 4.5h7.5M6 11.5h7.5" />
    </Svg>
  );
}

export function TaskIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="2.5" width="4" height="4" rx="1" />
      <path d="M2.8 11.6l1.2 1.2 2.2-2.6" />
      <path d="M8.5 4.5h5M8.5 11.5h5" />
    </Svg>
  );
}

export function EyeIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z" />
      <circle cx="8" cy="8" r="1.9" />
    </Svg>
  );
}

/** A picture with lines of text: found in the text of an image (ADR 0051). */
export function ImageTextIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="2.5" width="12" height="11" rx="1.5" />
      <path d="M4.5 6h7M4.5 8.5h7M4.5 11h4" />
    </Svg>
  );
}

/** A note on a screen: "on the desktop". */
export function DesktopIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="1.75" y="2.5" width="12.5" height="8.5" rx="1.25" />
      <path d="M6 14h4M8 11v3" />
      <path d="M8.5 4.75h3v2.5" />
    </Svg>
  );
}

/**
 * The desktop struck through: the note sits on the desktop, but its sticky note is hidden right
 * now because another project is active in Hangar (ADR 0028).
 */
export function DesktopHiddenIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4.5 2.5H13a1.25 1.25 0 0 1 1.25 1.25v6A1.25 1.25 0 0 1 13 11h-0.5M9.5 11H3a1.25 1.25 0 0 1-1.25-1.25V4.5" />
      <path d="M6 14h4M8 11v3" />
      <path d="M1.5 1.5l13 13" />
    </Svg>
  );
}

/** Line numbers: a column of short marks beside the lines of text. */
export function LineNumbersIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 4h1M2.5 8h1M2.5 12h1M6.5 4h7M6.5 8h7M6.5 12h4.5" />
    </Svg>
  );
}

/** A microphone, for dictation. */
export function MicrophoneIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="6" y="2" width="4" height="7.5" rx="2" />
      <path d="M3.75 7.5a4.25 4.25 0 0 0 8.5 0M8 11.75V14" />
    </Svg>
  );
}

/** A cloud with a tick: the note is synced to your server through Hangar Drive. */
export function CloudCheckIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4.5 12.75h7a3 3 0 0 0 .55-5.95 4.25 4.25 0 0 0-8.2 1.15 2.5 2.5 0 0 0 .65 4.8z" />
      <path d="M5.9 9.4l1.4 1.4 2.8-2.9" />
    </Svg>
  );
}

export function ChevronDownIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4.5 6.5L8 10l3.5-3.5" />
    </Svg>
  );
}

/** An arrow down onto a line: the "Update" pill where the notes leave no room for its word. */
export function UpdateIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M8 2.75v7.5M4.75 7 8 10.25 11.25 7M3.5 13.25h9" />
    </Svg>
  );
}

/** A pushpin: a note pinned to the top of the list (ADR 0015). */
export function PinIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M6 2.5h4M7 2.5v3.5L4.5 8.5h7L9 6V2.5M8 8.5v5" />
    </Svg>
  );
}

/** A paperclip: an attached file (ADR 0065). */
export function ClipIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M13 7.5l-5.2 5.2a3 3 0 0 1-4.3-4.3l5.7-5.7a2 2 0 0 1 2.9 2.9L6.5 11.2a1 1 0 0 1-1.4-1.4l5-5" />
    </Svg>
  );
}

/** A tray with an arrow into it: the inbox note (ADR 0068). */
export function InboxIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 9.5v4h11v-4M2.5 9.5H6l1 1.5h2l1-1.5h3.5M8 2.5v5.5M5.5 5.5 8 8l2.5-2.5" />
    </Svg>
  );
}

/** A calendar sheet: the note of the day (ADR 0015). */
export function CalendarIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 4h11v9.5h-11zM2.5 7h11M5.5 2.5v3M10.5 2.5v3" />
    </Svg>
  );
}

/** The sun coming up, apart from the calendar and the full sun of the theme: "Today" (ADR 0062). */
export function TodayIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2 12.5h12M4.75 12.5a3.25 3.25 0 0 1 6.5 0" />
      <path d="M8 3.5v2.75M3 7.25l1.5 1.5M13 7.25l-1.5 1.5" />
    </Svg>
  );
}

/** Two commits and a line branching off: the note of the project's branch (ADR 0027). */
export function BranchIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M5 5.5v5M11 5.5c0 2.75-6 1.75-6 5M6.5 4a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0M6.5 12a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0M12.5 4a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0" />
    </Svg>
  );
}

/** A small template sheet with lines: a new note from a template (ADR 0015). */
export function TemplateIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M3.5 2.5h9v11h-9zM5.75 5.5h4.5M5.75 8h4.5M5.75 10.5h2.5" />
    </Svg>
  );
}

/** A clock with an arrow turning back: a note's earlier versions (ADR 0019). */
export function HistoryIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.75 8a5.25 5.25 0 1 0 1.54-3.71M2.5 2.5v2.25h2.25M8 5v3.25l2 1.25" />
    </Svg>
  );
}

/** A paper plane: a note sent to Hangar, where it waits as a card. */
export function SendIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M13.5 2.5L2.5 7l4.5 2 2 4.5zM13.5 2.5L7 9" />
    </Svg>
  );
}

export function TrashIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 4.5h11M6.5 4.5V3h3v1.5M4 4.5l.7 8.5h6.6l.7-8.5" />
    </Svg>
  );
}

/** An archive box: the archive of finished notes (ADR 0032). */
export function ArchiveIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2 3.5h12v3H2zM3 6.5V13h10V6.5M6.5 9.25h3" />
    </Svg>
  );
}

/** The categories' button of the selection bar: a tag. */
export function TagIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 2.5h5.2l6 6a1.2 1.2 0 0 1 0 1.7l-3.5 3.5a1.2 1.2 0 0 1-1.7 0l-6-6V2.5Z" />
      <circle cx="5.5" cy="5.5" r="0.9" />
    </Svg>
  );
}

export function FolderIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M1.75 4.25v8h12.5v-6.5H7.5L6 4.25z" />
    </Svg>
  );
}

export function GearIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="8" r="2" />
      {/* A cog with eight teeth, not spokes: beside the sun of the theme switch it must not read
          as a second sun. */}
      <path d="M6.63 3.29 7 1.68 9 1.68 9.37 3.29 10.36 3.71 11.76 2.82 13.18 4.24 12.29 5.64 12.71 6.63 14.32 7 14.32 9 12.71 9.37 12.29 10.36 13.18 11.76 11.76 13.18 10.36 12.29 9.37 12.71 9 14.32 7 14.32 6.63 12.71 5.64 12.29 4.24 13.18 2.82 11.76 3.71 10.36 3.29 9.37 1.68 9 1.68 7 3.29 6.63 3.71 5.64 2.82 4.24 4.24 2.82 5.64 3.71z" />
    </Svg>
  );
}

export function PaletteIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="8" r="6" />
      <circle cx="5.5" cy="6.5" r="0.8" fill="currentColor" />
      <circle cx="8.5" cy="5" r="0.8" fill="currentColor" />
      <circle cx="10.8" cy="7.6" r="0.8" fill="currentColor" />
    </Svg>
  );
}

/** An error or a warning. */
export function AlertIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="8" r="6" />
      <path d="M8 4.8v3.6M8 10.9v.1" />
    </Svg>
  );
}

/** A quiet notice that something happened. */
export function InfoIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="8" r="6" />
      <path d="M8 7.4v3.8M8 5.1v.1" />
    </Svg>
  );
}

/** "All notes": a small stack of sheets. */
export function NotesIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2.75" y="4.25" width="8.5" height="9.5" rx="1.25" />
      <path d="M5.25 2.25h6.5a1.5 1.5 0 0 1 1.5 1.5v8" />
    </Svg>
  );
}

/** "General": one sheet with lines, notes that belong to no project. */
export function NoteIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="3" y="1.75" width="10" height="12.5" rx="1.25" />
      <path d="M5.5 5.5h5M5.5 8h5M5.5 10.5h3" />
    </Svg>
  );
}

/** Read only. */
export function LockIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="3.25" y="7" width="9.5" height="7" rx="1.25" />
      <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
    </Svg>
  );
}

/** The team level: two people side by side. */
export function TeamIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="6" cy="5.5" r="2.25" />
      <path d="M1.75 13.25c.4-2.3 2-3.5 4.25-3.5s3.85 1.2 4.25 3.5" />
      <path d="M10.75 3.6a2.25 2.25 0 0 1 0 4.3M12 9.9c1.2.45 2 1.55 2.25 3.35" />
    </Svg>
  );
}

/** The private level: one person. */
export function PersonIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="5.25" r="2.5" />
      <path d="M3.25 13.5c.45-2.6 2.25-4 4.75-4s4.3 1.4 4.75 4" />
    </Svg>
  );
}

/** The look "paper": cards in a grid. */
export function PaperLookIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="2" width="5" height="5" rx="1.25" />
      <rect x="9" y="2" width="5" height="5" rx="1.25" />
      <rect x="2" y="9" width="5" height="5" rx="1.25" />
      <rect x="9" y="9" width="5" height="5" rx="1.25" />
    </Svg>
  );
}

/** Cards packed into columns: "Tidy up cards". */
export function TidyIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="2" width="5" height="7" rx="1.25" />
      <rect x="9" y="2" width="5" height="3.5" rx="1.25" />
      <rect x="2" y="11.5" width="5" height="2.5" rx="1.25" />
      <rect x="9" y="8" width="5" height="6" rx="1.25" />
    </Svg>
  );
}

/** Cards that cannot be moved: an anchor. */
export function CardsFixedIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="3.5" r="1.75" />
      <path d="M8 5.25V14M5.5 7.75h5M2.5 9.25c.25 2.75 2.5 4.75 5.5 4.75s5.25-2 5.5-4.75" />
    </Svg>
  );
}

/** Straight down; turned by the styles where it points up. */
export function ArrowDownIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M8 2.75v10.5M3.75 9 8 13.25 12.25 9" />
    </Svg>
  );
}

/** Cards that come to rest on the grid: a magnet. */
export function CardsSnapIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 2.5h3.25v5.75a2.25 2.25 0 0 0 4.5 0V2.5h3.25v5.75a5.5 5.5 0 0 1-11 0z" />
      <path d="M2.5 5.5h3.25M10.25 5.5h3.25" />
    </Svg>
  );
}

/** Cards that lie anywhere: two slips, one over the other. */
export function CardsFreeIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M5.5 9.5H3.25A1.25 1.25 0 0 1 2 8.25v-5C2 2.56 2.56 2 3.25 2h5c.69 0 1.25.56 1.25 1.25V4" />
      <rect x="6.25" y="6.75" width="7.75" height="7.25" rx="1.25" />
    </Svg>
  );
}

/** The look "hangar": a window with a list column and a note under its header. */
export function HangarLookIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.5" />
      <path d="M6.25 2.75v10.5M6.25 6h8" />
    </Svg>
  );
}

export function SunIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <circle cx="8" cy="8" r="2.75" />
      <path d="M8 1.5v1.25M8 13.25v1.25M1.5 8h1.25M13.25 8h1.25M3.4 3.4l.9.9M11.7 11.7l.9.9M3.4 12.6l.9-.9M11.7 4.3l.9-.9" />
    </Svg>
  );
}

export function MoonIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M13.5 9.6A5.75 5.75 0 0 1 6.4 2.5a5.75 5.75 0 1 0 7.1 7.1z" />
    </Svg>
  );
}

/** The chat with an AI (ADR 0050). */
export function SparkleIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M7 2.5l1.3 3.7L12 7.5 8.3 8.8 7 12.5 5.7 8.8 2 7.5l3.7-1.3zM12.5 10.5v3M11 12h3" />
    </Svg>
  );
}

/** Two computers: a text goes from this one to the other. */
export function NetworkIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="1.5" y="2.5" width="8" height="5.5" rx="1" />
      <rect x="6.5" y="8" width="8" height="5.5" rx="1" fill="none" />
    </Svg>
  );
}

export function CloudIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4.5 12.75h7a3 3 0 0 0 .55-5.95 4.25 4.25 0 0 0-8.2 1.15 2.5 2.5 0 0 0 .65 4.8z" />
    </Svg>
  );
}

export function StopIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="4" y="4" width="8" height="8" rx="1.5" fill="currentColor" />
    </Svg>
  );
}

/** A sheet coming out of a printer. */
export function PrintIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4.5 6V2.5h7V6M4.5 11.5h-2V6h11v5.5h-2M4.5 9.5h7v4h-7z" />
    </Svg>
  );
}

export function PencilIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M3 13l.7-3L10.5 3.2a1.4 1.4 0 0 1 2 0l.3.3a1.4 1.4 0 0 1 0 2L6 12.3zM9.3 4.4l2.3 2.3" />
    </Svg>
  );
}

export function CopyIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="5.5" y="5.5" width="8" height="8" rx="1.2" />
      <path d="M3.5 10.5h-1v-8h8v1" />
    </Svg>
  );
}

/** Out of the app: an arrow leaving a tray. */
export function ExportIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M8 10V2.5M5 5.3l3-2.8 3 2.8M2.5 9.5v4h11v-4" />
    </Svg>
  );
}

/** Into the app: an arrow into a tray. */
export function ImportIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M8 2.5V10M5 7.2L8 10l3-2.8M2.5 9.5v4h11v-4" />
    </Svg>
  );
}

export function UndoIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M5.5 3L2.5 6l3 3M2.5 6h7a3.5 3.5 0 0 1 0 7H6" />
    </Svg>
  );
}

export function RedoIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M10.5 3l3 3-3 3M13.5 6h-7a3.5 3.5 0 0 0 0 7H10" />
    </Svg>
  );
}

/** All of the text, marked. */
export function SelectAllIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.2" strokeDasharray="2 2" />
      <path d="M5.5 6.5h5M5.5 9.5h5" />
    </Svg>
  );
}

export function BoldIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M5 3h3.7a2.4 2.4 0 0 1 0 4.8H5zM5 7.8h4.3a2.6 2.6 0 0 1 0 5.2H5z" />
    </Svg>
  );
}

export function ItalicIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M7 3h4.5M4.5 13H9M9.5 3l-3 10" />
    </Svg>
  );
}

export function StrikeIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 8h11M11.3 4.8C10.8 3.6 9.6 3 8 3 6 3 4.7 4 4.7 5.4c0 1 .6 1.7 1.7 2.2M4.6 11c.5 1.3 1.7 2 3.4 2 2 0 3.4-1 3.4-2.5 0-.4-.1-.8-.3-1.1" />
    </Svg>
  );
}

export function HeadingIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M4 3v10M12 3v10M4 8h8" />
    </Svg>
  );
}

export function LinkIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.2-2.2a2.6 2.6 0 0 0-3.7-3.7l-.9.9" />
      <path d="M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.3 9a2.6 2.6 0 0 0 3.7 3.7l.9-.9" />
    </Svg>
  );
}

/** Rows with room between them: the spacing of list and sidebar (ADR 0081). */
export function ListDensityIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M6 3h7.5M6 8h7.5M6 13h7.5" />
      <path d="M2.5 3h.5M2.5 8h.5M2.5 13h.5" />
    </Svg>
  );
}

export function SidebarIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="2" y="3" width="12" height="10" rx="1.5" />
      <path d="M6 3v10" />
    </Svg>
  );
}

/** Arrows apart: the note alone fills the window (the focus mode). */
export function ExpandIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M9.5 2.5h4v4M13.5 2.5l-4 4M6.5 13.5h-4v-4M2.5 13.5l4-4" />
    </Svg>
  );
}

/** Arrows together: back from it. */
export function CollapseIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M13 6.5H9.5V3M9.5 6.5l4-4M3 9.5h3.5V13M6.5 9.5l-4 4" />
    </Svg>
  );
}

/** Indented lines: the sections of a note. */
export function OutlineIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M2.5 4h11M5.5 8h8M8.5 12h5" />
    </Svg>
  );
}

export function KeyboardIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <rect x="1.5" y="4" width="13" height="8.5" rx="1.5" />
      <path d="M4.3 7h.1M6.8 7h.1M9.2 7h.1M11.7 7h.1M5.3 9.8h5.4" />
    </Svg>
  );
}

/** A clock with its hand turned forward: "Show again later" (ADR 0074). */
export function LaterIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M13.5 8a5.5 5.5 0 1 1-1.7-4M13.5 2.5V5H11M8 5.2V8l2 1.3" />
    </Svg>
  );
}

/** A part leaving the page: "Move into its own note" (ADR 0075). */
export function SplitIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M9 2.5H3.5v11h9V8" />
      <path d="M10 6l3.5-3.5M10.5 2.5h3v3" />
    </Svg>
  );
}

/** Two lines of work becoming one: "Merge notes" (ADR 0075). */
export function MergeIcon(props: IconProps) {
  return (
    <Svg {...props}>
      <path d="M3 2.5l5 5.5 5-5.5M8 8v5.5" />
    </Svg>
  );
}
