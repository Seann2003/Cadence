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
export const providerName = (provider?: string) =>
  provider === "claude" ? "Claude" : "Codex";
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
  claude: string | null;
  claude_error: string | null;
  tasks: Task[];
  projects: string[];
  local_projects: string[];
  selected: string | null;
  concurrency: number;
  slots: { used: number; detached: number; uncertain: number };
  checking: boolean;
  quotas: Quota[];
  resets: number | null;
  provider: string | null;
  error: string | null;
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
export type Scope = "all" | "needs" | "project";
export type Entry = Task | ExternalSession;

export function groupedTasks(
  tasks: Task[],
  sidebar: SidebarData,
  scope: Scope,
  project: string,
) {
  const groups = new Map<string, Entry[]>();
  const current = sidebar.groups[project] ?? project;
  function add(group: string, row: Entry) {
    if (scope === "project" && group !== current) return;
    if (!groups.has(group)) groups.set(group, []);
    groups.get(group)!.push(row);
  }
  for (const task of tasks) {
    if (scope !== "needs" || needs(task))
      add(sidebar.groups[task.repo] ?? task.repo, task);
  }
  if (scope !== "needs") for (const s of sidebar.sessions) add(s.group, s);
  return groups;
}

export function compactRows(rows: Entry[], selected?: string) {
  return rows.filter(
    (row, i) =>
      i < 4 ||
      ("status" in row &&
        (row.id === selected || row.unread || active(row) || needs(row))),
  );
}
