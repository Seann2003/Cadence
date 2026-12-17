import { useLayoutEffect, useRef, useState } from "react";
import {
  IconBrandClaude,
  IconBrandOpenai,
  IconChevronDown,
  IconChevronRight,
  IconGitBranch,
  IconTerminal2,
} from "@tabler/icons-react";
import {
  active,
  compactRows,
  folder,
  groupedTasks,
  needs,
  providerName,
  type Entry,
  type Scope,
  type SidebarData,
  type Task,
} from "./model";
import "./sidebar.css";

type Props = {
  selected?: string;
  busy: boolean;
  choose: (row: Entry) => void;
};

export function SessionRow({
  row,
  selected,
  busy,
  choose,
  search,
}: Props & { row: Entry; search?: boolean }) {
  const task = "status" in row ? row : null;
  const unread = task?.unread;
  const status =
    task?.status === "Approval"
      ? "Needs approval"
      : (task?.status ?? "CLI history");
  const tone = !task
    ? "muted"
    : needs(task)
      ? "amber"
      : active(task)
        ? "blue"
        : "";
  const Brand = row.provider === "claude" ? IconBrandClaude : IconBrandOpenai;
  const branch = row.branch?.replace(
    /^cadence\/([0-9a-f]{8})-.+$/,
    "cadence/$1",
  );
  return (
    <button
      className="item list-group-item sessionRow"
      disabled={busy}
      aria-current={task?.id === selected && !!task}
      title={[
        row.title,
        providerName(row.provider),
        "cwd" in row ? row.cwd : row.repo,
        row.branch,
      ]
        .filter(Boolean)
        .join("\n")}
      onClick={() => choose(row)}
    >
      <Brand
        className={row.provider === "claude" ? "claudeMark" : "codexMark"}
        aria-label={providerName(row.provider)}
        role="img"
      />
      <span className="grow">
        <span className="clip">{row.title}</span>
        <span className="caption">
          <span className={tone}>{status}</span>
          {search ? (
            <span className="clip">{folder(row.repo)}</span>
          ) : branch ? (
            <>
              <IconGitBranch />
              <span className="clip">{branch}</span>
            </>
          ) : "updated" in row ? (
            <span className="clip">
              {new Date(row.updated * 1000).toLocaleDateString()}
            </span>
          ) : null}
        </span>
      </span>
      {unread ? (
        <span className="unread" role="img" aria-label="Unread reply" />
      ) : !task ? (
        <IconTerminal2 className="muted" />
      ) : null}
    </button>
  );
}

export const entryKey = (row: Entry) =>
  "status" in row ? row.id : row.provider + "/" + row.id;

export function TaskList({
  tasks,
  sidebar,
  scope,
  project,
  ...props
}: Props & {
  tasks: Task[];
  sidebar: SidebarData;
  scope: Scope;
  project: string;
}) {
  const [folded, fold] = useState<Record<string, boolean>>({});
  const [expanded, expand] = useState<Record<string, boolean>>({});
  const groups = groupedTasks(tasks, sidebar, scope, project);
  const list = useRef<HTMLDivElement>(null);
  // A task opened from search or created from a CLI session may be in a folded group.
  const selectedGroup = sidebar.groups[project] ?? project;
  useLayoutEffect(() => {
    const key = scope + "/" + selectedGroup;
    fold((prev) => (prev[key] ? { ...prev, [key]: false } : prev));
  }, [props.selected, selectedGroup, scope]);
  const positions = useRef(new Map<string, number>());
  const view = scope === "project" ? project : scope;
  useLayoutEffect(() => {
    const el = list.current!;
    el.scrollTop = positions.current.get(view) ?? 0;
    return () => {
      positions.current.set(view, el.scrollTop);
    };
  }, [view]);
  const paths = Array.from(groups.keys());
  const names = new Set<string>(),
    repeated = new Set<string>();
  for (const path of paths) {
    const name = folder(path)!;
    if (names.has(name)) repeated.add(name);
    names.add(name);
  }
  return (
    <div className="items list-group sessions" ref={list}>
      {paths.map((path) => {
        const rows = groups.get(path)!;
        const compact = compactRows(rows, props.selected);
        const more = rows.length - compact.length;
        const key = scope + "/" + path;
        const closed = folded[key];
        const unread = rows.filter((r) => "status" in r && r.unread).length;
        const name = folder(path) || path;
        return (
          <section key={key}>
            <button
              className="projectHeading"
              title={path}
              aria-expanded={!closed}
              onClick={() => fold({ ...folded, [key]: !closed })}
            >
              {closed ? <IconChevronRight /> : <IconChevronDown />}
              <span className="clip">{repeated.has(name) ? path : name}</span>
              {closed && unread > 0 && (
                <span
                  className="unread"
                  role="img"
                  aria-label={unread + " unread"}
                />
              )}
              <span className="push">{rows.length}</span>
            </button>
            {!closed && (
              <>
                {(expanded[key] ? rows : compact).map((row) => (
                  <SessionRow key={entryKey(row)} row={row} {...props} />
                ))}
                {more > 0 && (
                  <button
                    className="moreRows"
                    aria-expanded={!!expanded[key]}
                    onClick={() =>
                      expand({ ...expanded, [key]: !expanded[key] })
                    }
                  >
                    {expanded[key] ? "Show less" : "Show " + more + " more"}
                  </button>
                )}
              </>
            )}
          </section>
        );
      })}
      {!groups.size && (
        <p className="hint">
          {scope === "needs"
            ? "Nothing needs attention."
            : project
              ? "Create your first task."
              : "Add or choose a project."}
        </p>
      )}
    </div>
  );
}
