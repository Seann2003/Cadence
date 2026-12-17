import { providerIcon } from "./ProviderIcon";
import { useLayoutEffect, useRef, useState } from "react";
import {
  IconAlertTriangle,
  IconChevronDown,
  IconChevronRight,
  IconCircleCheck,
  IconDots,
  IconFolders,
  IconLoader2,
  IconPlus,
  IconTerminal2,
} from "@tabler/icons-react";
import {
  chatStatus,
  compactRows,
  folder,
  providerName,
  sidebarSections,
  type Entry,
  type Scope,
  type SidebarData,
  type SidebarView,
  type Task,
} from "./model";
import "./sidebar.css";

type Props = {
  selected?: string;
  busy: boolean;
  choose: (row: Entry) => void;
  /** Opens the "move to group" dialog for a chat. */
  organize?: (task: Task) => void;
};

function StatusIcon({ tone, label }: { tone: string; label: string }) {
  if (label === "Working")
    return <IconLoader2 className="blue spin" aria-hidden />;
  if (tone === "amber" || tone === "red")
    return <IconAlertTriangle className={tone} aria-hidden />;
  if (tone === "green")
    return <IconCircleCheck className="green" aria-hidden />;
  return null;
}

export function SessionRow({
  row,
  selected,
  busy,
  choose,
  organize,
  projectPath,
}: Props & { row: Entry; projectPath?: string }) {
  const task = "status" in row ? row : null;
  const status = task
    ? chatStatus(task)
    : { label: "CLI history", tone: "muted" };
  const Brand = providerIcon(row.provider);
  const project = folder(row.repo) || row.repo;
  return (
    <div className="sessionWrap">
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
          className={row.provider + "Mark"}
          aria-label={providerName(row.provider)}
          role="img"
        />
        <span className="grow">
          <span className="clip">{row.title}</span>
          <span className="caption">
            <span className={"state " + status.tone}>
              <StatusIcon {...status} />
              {status.label}
            </span>
            {row.repo !== projectPath && (
              <span className="clip project">{project}</span>
            )}
          </span>
        </span>
        {task?.unread ? (
          <span className="unread" role="img" aria-label="Unread reply" />
        ) : !task ? (
          <IconTerminal2 className="muted" />
        ) : null}
      </button>
      {task && organize && (
        <button
          className="ic rowAction"
          title="Move to group"
          aria-label={"Move " + row.title + " to a group"}
          disabled={busy}
          onClick={() => organize(task)}
        >
          <IconFolders />
        </button>
      )}
    </div>
  );
}

export const entryKey = (row: Entry) =>
  "status" in row ? row.id : row.provider + "/" + row.id;

export function TaskList({
  tasks,
  sidebar,
  scope,
  projects,
  view,
  newChat,
  editGroup,
  ...props
}: Props & {
  tasks: Task[];
  sidebar: SidebarData;
  scope: Scope;
  projects: string[];
  view: SidebarView;
  newChat: (path: string) => void;
  editGroup: (id: string) => void;
}) {
  const [folded, fold] = useState<Record<string, boolean>>({});
  const [expanded, expand] = useState<Record<string, boolean>>({});
  const sections = sidebarSections(tasks, sidebar, scope, projects, view);
  const list = useRef<HTMLDivElement>(null);
  // A chat opened from search or created elsewhere may be in a folded section.
  const selectedSection = sections.find((s) =>
    s.rows.some((r) => "status" in r && r.id === props.selected),
  )?.key;
  useLayoutEffect(() => {
    if (!selectedSection) return;
    const key = scope + "/" + selectedSection;
    fold((prev) => (prev[key] ? { ...prev, [key]: false } : prev));
  }, [props.selected, selectedSection, scope]);
  const positions = useRef(new Map<string, number>());
  useLayoutEffect(() => {
    const el = list.current!;
    el.scrollTop = positions.current.get(scope) ?? 0;
    return () => {
      positions.current.set(scope, el.scrollTop);
    };
  }, [scope]);
  const names = new Set<string>(),
    repeated = new Set<string>();
  for (const { path } of sections) {
    if (!path) continue;
    const name = folder(path)!;
    if (names.has(name)) repeated.add(name);
    names.add(name);
  }
  return (
    <div className="items list-group sessions" ref={list}>
      {sections.map(({ key: id, name: label, path, group, rows }) => {
        const compact = compactRows(rows, props.selected);
        const more = rows.length - compact.length;
        const key = scope + "/" + id;
        const closed = folded[key];
        const unread = rows.filter((r) => "status" in r && r.unread).length;
        const name = path ? folder(path) || path : label;
        return (
          <section key={key}>
            <div className="sectionHead">
              <button
                className="projectHeading"
                title={path ?? label}
                aria-expanded={!closed}
                onClick={() => fold({ ...folded, [key]: !closed })}
              >
                {closed ? <IconChevronRight /> : <IconChevronDown />}
                {group && <IconFolders className="accent" />}
                <span className={path ? "clip path" : "clip"}>
                  {path && repeated.has(name) ? path : name}
                </span>
                {closed && unread > 0 && (
                  <span
                    className="unread"
                    role="img"
                    aria-label={unread + " unread"}
                  />
                )}
                <span className="push">{rows.length}</span>
              </button>
              {path ? (
                <button
                  className="ic headAction"
                  title={"New chat in " + name}
                  aria-label={"New chat in " + name}
                  disabled={props.busy}
                  onClick={() => newChat(path)}
                >
                  <IconPlus />
                </button>
              ) : (
                <button
                  className="ic headAction"
                  title="Rename or delete group"
                  aria-label={"Edit group " + label}
                  disabled={props.busy}
                  onClick={() => editGroup(group!)}
                >
                  <IconDots />
                </button>
              )}
            </div>
            {!closed && (
              <>
                {(expanded[key] ? rows : compact).map((row) => (
                  <SessionRow
                    key={entryKey(row)}
                    row={row}
                    projectPath={path}
                    {...props}
                  />
                ))}
                {!rows.length && (
                  <p className="emptySection">
                    {group
                      ? "Move chats here from their row menu."
                      : "No chats yet."}
                  </p>
                )}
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
      {!sections.length && (
        <p className="hint">
          {scope === "needs"
            ? "Nothing needs attention."
            : projects.length
              ? "No projects selected. Choose projects to show."
              : "Add a project to start a chat."}
        </p>
      )}
    </div>
  );
}
