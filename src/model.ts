export type Task = {
  id: string;
  repo: string;
  base: string;
  local: boolean;
  title: string;
  status: string;
  budget: number;
  tokens: number | null;
  warned: boolean;
  draft: string;
  last_message_id: number | null;
  detached_run: string | null;
  agent_count: number;
  agent_revision: number | null;
  provider: string;
  mode: string;
  mode_override: string | null;
  setup_pending: boolean;
  cleaned: boolean;
  has_thread: boolean;
  branch: string | null;
  unread: boolean;
  model: string | null;
  effort: string | null;
  fast: boolean;
};
export type Message = {
  id: number;
  role: string;
  provider?: string | null;
  body: string;
  peer?: string | null;
  delivery?:
    | "accepted"
    | "sending"
    | "unconfirmed"
    | "rejected"
    | "local"
    | null;
};
export type Approval = {
  agent?: string | null;
  key: string;
  command: string;
  cwd: string;
  reason: string;
};
export type Harness = {
  checking: boolean;
  id: string;
  name: string;
  version: string | null;
  error: string | null;
  modes: string[];
  helpers: boolean;
  summaries: boolean;
  metered: boolean;
  quota: boolean;
  fileApprovals: boolean;
  needsGrant: boolean;
  notice: string;
};
export const providerName = (id?: string) =>
  id ? id[0].toUpperCase() + id.slice(1) : "Unknown provider";
export function newProvider(providers: Harness[], remembered: string | null) {
  return (
    providers.find((p) => p.id === remembered)?.id ??
    providers.find((p) => p.version)?.id ??
    providers[0]?.id
  );
}
export type Policy = {
  identity: string;
  mode: string;
  setup: string;
  claude_trusted: boolean;
  concurrency: number | null;
  cross_review: boolean;
};
export type Snapshot = {
  previews?: Record<string, string>;
  sending?: Record<string, number>;
  steering?: Record<string, string>;
  links?: [string, string][];
  meters?: Record<string, import("./Metering").Meter>;
  policies: Record<string, Policy>;
  providers: Harness[];
  tasks: Task[];
  projects: string[];
  git_projects: string[];
  selected: string | null;
  concurrency: number;
  slots: { used: number; detached: number; uncertain: number };
  checking: boolean;
  quotas: Quota[];
  resets: number | null;

  approvals: Record<string, Approval[]>;
};
export function usage(t: Pick<Task, "budget" | "tokens" | "warned">) {
  const used = t.tokens;
  const percent =
    t.budget && used !== null ? Math.floor((100 * used) / t.budget) : null;
  return {
    percent,
    atCap: percent !== null && percent >= 100,
    warn: percent !== null && percent >= 90 && percent < 100 && !t.warned,
    remaining: used === null || !t.budget ? null : Math.max(0, t.budget - used),
  };
}
export const active = (t: Task) =>
  ["Starting", "Running", "Approval", "Queued"].includes(t.status);
export const needs = (t: Task) =>
  ["Approval", "Detached", "Check workspace", "Failed", "Interrupted"].includes(
    t.status,
  );
export const folder = (path: string) => path.split("/").at(-1);

// Preserve the chronological boundary around every permission, error and reply.
export function timeline(messages: Message[]) {
  const rows: (Message & { events: string[] })[] = [];
  for (const message of messages) {
    const previous = rows.at(-1);
    if (message.role === "activity" && previous?.role === "activity")
      previous.events.push(message.body);
    else
      rows.push({
        ...message,
        events: message.role === "activity" ? [message.body] : [],
      });
  }
  return rows;
}

export type Preview = {
  key: string;
  tip: string;
  target: string;
  blocked: string | null;
  patch: string;
  reviewed: boolean;
  result: string;
};
export type Quota = {
  provider: string;
  id: number;
  name: string;
  kind: string;
  minutes: number | null;
  used: number;
  reset: number;
  dismissed: boolean;
};
export function quotaWindow(q: Quota) {
  const n = q.minutes;
  return !n
    ? q.kind
    : n % 1440 === 0
      ? n / 1440 + "d"
      : n % 60 === 0
        ? n / 60 + "h"
        : n + "m";
}
export function allowanceWarning(quotas: Quota[], now: number) {
  return quotas.find(
    (q) => q.reset * 1000 > now && q.used >= 90 && !q.dismissed,
  );
}

export function resetIn(reset: number, now: number) {
  const mins = Math.max(0, Math.ceil((reset * 1000 - now) / 60000));
  if (mins < 60) return mins + "m";
  if (mins < 1440)
    return (
      Math.floor(mins / 60) + "h" + (mins % 60 ? " " + (mins % 60) + "m" : "")
    );
  const hours = Math.floor((mins % 1440) / 60);
  return Math.floor(mins / 1440) + "d" + (hours ? " " + hours + "h" : "");
}

export type ExternalSession = {
  provider: string;
  id: string;
  cwd: string;
  repo: string;
  group: string;
  title: string;
  branch: string;
  local: boolean;
  updated: number;
  stamp: string | null;
};
export type SidebarData = {
  enabled: boolean;
  groups: Record<string, string>;
  sessions: ExternalSession[];
  warnings: string[];
};
export type Scope = "all" | "needs";
export type Entry = Task | ExternalSession;
export const NEW_CHAT = "New chat";

// What a chat is doing, in words and a tone, for the sidebar.
export function chatStatus(t: Task): { label: string; tone: string } {
  switch (t.status) {
    case "Approval":
      return { label: "Needs approval", tone: "amber" };
    case "Starting":
    case "Running":
      return { label: "Working", tone: "blue" };
    case "Queued":
      return { label: "Queued", tone: "muted" };
    case "Stopping":
      return { label: "Stopping", tone: "muted" };
    case "Preparing":
      return { label: "Preparing", tone: "muted" };
    case "Finished":
      return { label: "Done", tone: "green" };
    case "Failed":
      return { label: "Failed", tone: "red" };
    case "Interrupted":
      return { label: "Interrupted", tone: "amber" };
    case "Detached":
    case "Check workspace":
      return { label: "Check workspace", tone: "amber" };
    case "Stopped":
      return { label: "Stopped", tone: "muted" };
    default:
      return {
        label: t.last_message_id === null ? "New" : "Idle",
        tone: "muted",
      };
  }
}

// Sidebar preferences stay on this Mac. `projects: null` shows every project.
export type ChatGroup = { id: string; name: string; chats: string[] };
export type SidebarView = { projects: string[] | null; groups: ChatGroup[] };
const viewKey = "cadence.sidebarView";
export function loadView(): SidebarView {
  try {
    const v = JSON.parse(localStorage.getItem(viewKey) ?? "null");
    const strings = (a: unknown) =>
      Array.isArray(a) && a.every((x) => typeof x === "string");
    return {
      projects: strings(v?.projects) ? v.projects : null,
      groups: Array.isArray(v?.groups)
        ? v.groups.filter(
            (g: ChatGroup) =>
              typeof g?.id === "string" &&
              typeof g.name === "string" &&
              strings(g.chats),
          )
        : [],
    };
  } catch {
    return { projects: null, groups: [] };
  }
}
export const saveView = (v: SidebarView) =>
  localStorage.setItem(viewKey, JSON.stringify(v));

export type Section = {
  key: string;
  name: string;
  /** Project path, for project sections. */
  path?: string;
  /** Custom group id, for custom sections. */
  group?: string;
  rows: Entry[];
};
export function sidebarSections(
  tasks: Task[],
  sidebar: SidebarData,
  scope: Scope,
  projects: string[],
  view: SidebarView,
): Section[] {
  const groupOf = (repo: string) => sidebar.groups[repo] ?? repo;
  const shown = (path: string) =>
    !view.projects || view.projects.includes(path);
  const placed = new Map<string, string>();
  for (const g of view.groups) for (const c of g.chats) placed.set(c, g.id);
  const custom = view.groups.map(
    (g): Section => ({ key: "g/" + g.id, name: g.name, group: g.id, rows: [] }),
  );
  const byProject = new Map<string, Section>();
  const projectSection = (path: string) => {
    if (!byProject.has(path))
      byProject.set(path, { key: "p/" + path, name: path, path, rows: [] });
    return byProject.get(path)!;
  };
  function add(path: string, row: Entry) {
    if (!shown(path)) return;
    const g = "status" in row ? placed.get(row.id) : undefined;
    const section = g && custom.find((s) => s.group === g);
    (section || projectSection(path)).rows.push(row);
  }
  for (const task of tasks)
    if (scope !== "needs" || needs(task)) add(groupOf(task.repo), task);
  if (scope !== "needs") {
    for (const s of sidebar.sessions) add(s.group, s);
    // Every open project gets a section, so a chat is one click away.
    for (const path of projects) if (shown(path)) projectSection(path);
  }
  return [
    // Empty groups stay visible in "All" so they can be filled or deleted.
    ...custom.filter((s) => s.rows.length || scope === "all"),
    ...byProject.values(),
  ];
}

export function compactRows(rows: Entry[], selected?: string) {
  return rows.filter(
    (row, i) =>
      i < 4 ||
      ("status" in row &&
        (row.id === selected || row.unread || active(row) || needs(row))),
  );
}
