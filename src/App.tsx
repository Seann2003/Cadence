import { useEffect, useRef, useState, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  IconWaveform,
  IconEdit,
  IconFolderPlus,
  IconFolder,
  IconChevronDown,
  IconSearch,
  IconInbox,
  IconCheck,
  IconAlertCircle,
  IconLoader2,
  IconClock,
  IconCircleCheck,
  IconBrandOpenai,
  IconShieldCheck,
  IconTerminal2,
  IconGitBranch,
  IconArrowUp,
  IconGitCompare,
  IconGauge,
  IconX,
  IconSquare,
  IconLock,
  IconTrash,
  IconRefresh,
  IconPlus,
  IconArrowRight,
  IconInfoCircle,
  IconDots,
  IconLayoutSidebar,
} from "@tabler/icons-react";
import {
  active,
  needs,
  folder,
  usage,
  type Task,
  type Preview,
  quotaWindow,
  allowanceWarning,
  type Snapshot,
  type Message,
} from "./model";
import { Usage } from "./Usage";
import { Projects } from "./Projects";
import { Conversation } from "./Conversation";
import "./graphite.css";

// macOS WebViews may not expose randomUUID for a custom URL scheme.
function actionId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  return [...bytes]
    .map(
      (v, i) =>
        ([4, 6, 8, 10].includes(i) ? "-" : "") +
        v.toString(16).padStart(2, "0"),
    )
    .join("");
}
const initial: Snapshot = {
  tasks: [],
  projects: [],
  selected: null,
  concurrency: 2,
  quotas: [],
  resets: null,
  provider: null,
  error: null,
  approvals: {},
};
const fmt = (n: number | null) => (n === null ? "Unknown" : n.toLocaleString());
function Status({ t }: { t: Task }) {
  if (needs(t)) return <IconAlertCircle className="amber" />;
  if (t.status === "Queued") return <IconClock className="muted" />;
  if (active(t)) return <IconLoader2 className="blue" />;
  return t.status === "Finished" ? (
    <IconCircleCheck className="green" />
  ) : (
    <IconGitBranch className="muted" />
  );
}
function Modal({
  title,
  children,
  close,
  busy,
}: {
  busy: boolean;
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    dialog.current
      ?.querySelector<HTMLInputElement>("input:not([type=hidden])")
      ?.focus();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="modal-content"
      aria-label={title}
      onCancel={(e) => {
        if (busy) e.preventDefault();
        else close();
      }}
    >
      <div className="line">
        <h2>{title}</h2>
        <button
          className="ic push"
          disabled={busy}
          aria-label="Close"
          onClick={close}
        >
          <IconX />
        </button>
      </div>
      {children}
    </dialog>
  );
}
function Meter({ task }: { task: Task }) {
  const { percent } = usage(task);
  return (
    <>
      <span className="line">
        <IconGauge />
        Task tokens
        <b className="push">
          {percent === null ? fmt(task.tokens) : percent + "%"}
        </b>
      </span>
      {percent !== null && (
        <span className="bar progress">
          <i
            className="progress-bar"
            style={{ width: Math.min(100, percent) + "%" }}
          />
        </span>
      )}
    </>
  );
}
function App() {
  const [data, setData] = useState(initial),
    [repo, setRepo] = useState<string | null>(null),
    [selected, select] = useState(""),
    [filter, setFilter] = useState(false);
  const [modal, open] = useState(""),
    [error, fail] = useState(""),
    [busy, setBusy] = useState(false),
    [search, query] = useState("");
  const [candidate, setCandidate] = useState<{
    path: string;
    files: string[];
  } | null>(null);
  const [patch, setPatch] = useState<Preview | null>(null),
    [matches, setMatches] = useState<string[]>([]),
    [messages, setMessages] = useState<Message[]>([]),
    [draft, setDraft] = useState("");
  const [limit, setLimit] = useState(0),
    [pending, setPending] = useState(""),
    [page, setPage] = useState(0);
  const [focusMode, focus] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null),
    feed = useRef<HTMLDivElement>(null),
    loading = useRef(false);
  const project = repo ?? data.selected ?? data.projects[0] ?? "";
  const here = data.tasks.filter((t) => t.repo === project);
  const task = here.find((t) => t.id === selected) ?? here[0];
  const id = task?.id;
  const info = task && usage(task);
  const quotas = data.quotas.filter((q) => q.reset * 1000 > Date.now());
  const warning =
    task && !info.warn ? allowanceWarning(quotas, Date.now()) : undefined;
  const dismissWarning = () =>
    perform(() =>
      warning
        ? invoke("dismiss_quota", { id: warning.id, reset: warning.reset })
        : invoke("dismiss", { id }),
    );
  useEffect(() => {
    if (!data.quotas.length) return;
    const delay =
      Math.min(...data.quotas.map((q) => q.reset)) * 1000 - Date.now();
    const timer = window.setTimeout(
      () => refresh().catch((e) => fail(String(e))),
      Math.min(2147483647, Math.max(1000, delay + 500)),
    );
    return () => clearTimeout(timer);
  }, [data.quotas]);
  const canSend =
    !!task &&
    !active(task) &&
    !info.atCap &&
    task.status !== "Check workspace" &&
    !!data.provider;
  const req = id && data.approvals[id]?.[0];
  const visible = filter ? data.tasks.filter(needs) : here;
  const close = () => {
    setCandidate(null);
    open("");
    query("");
    fail("");
  };
  const change = (path: string, key = "") => {
    setRepo(path);
    setFilter(false);
    invoke("select_project", { repo: path }).catch((e) => fail(String(e)));
    select(key);
    setPatch(null);
    close();
  };
  useEffect(() => {
    setMatches([]);
    if (!search.trim()) return;
    let ignore = false;
    const timer = setTimeout(
      () =>
        invoke<string[]>("search_messages", { text: search })
          .then((ids) => {
            if (!ignore) setMatches(ids);
          })
          .catch((e) => {
            if (!ignore) fail(String(e));
          }),
      140,
    );
    return () => {
      ignore = true;
      clearTimeout(timer);
    };
  }, [search]);
  const refreshNumber = useRef(0);
  async function refresh() {
    const n = ++refreshNumber.current;
    const snapshot = await invoke<Snapshot>("snapshot");
    if (n === refreshNumber.current) setData(snapshot);
  }
  async function perform(f: () => Promise<void>) {
    if (loading.current) return;
    loading.current = true;
    setBusy(true);
    fail("");
    try {
      await f();
      await refresh();
    } catch (e) {
      fail(String(e));
    } finally {
      setBusy(false);
      loading.current = false;
    }
  }
  useEffect(() => {
    let timer: number | undefined;
    const unsub = listen("changed", () => {
      if (!timer)
        timer = window.setTimeout(() => {
          timer = undefined;
          refresh().catch((e) => fail(String(e)));
        }, 90);
    });
    unsub.then(refresh).catch((e) => fail(String(e)));
    return () => {
      unsub.then((fn) => fn());
      clearTimeout(timer);
    };
  }, []);
  useEffect(() => {
    function keyboard(e: KeyboardEvent) {
      if (e.key === "Escape" && !modal && (info?.warn || warning)) {
        dismissWarning();
        return;
      }
      if (!e.metaKey || busy || (modal && modal !== "Projects")) return;
      if (e.code === "KeyN" && e.altKey) {
        e.preventDefault();
        change("");
        return;
      }
      if (/^Digit[1-9]$/.test(e.code)) {
        const project = data.projects[Number(e.code.slice(-1)) - 1];
        if (project) {
          e.preventDefault();
          change(project);
        }
        return;
      }
      if (modal) return;
      if (e.code === "KeyP") {
        e.preventDefault();
        open("Projects");
      }

      if (e.key === "\\") {
        e.preventDefault();
        focus((v) => !v);
      }
      if (e.key === "k") {
        e.preventDefault();
        open("Search tasks");
      }
      if (e.key === "n") {
        e.preventDefault();
        open(project ? "New task" : "Projects");
      }
    }
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, [modal, project, id, info?.warn, warning, busy, data.projects]);
  useEffect(() => {
    setDraft(task?.draft ?? "");
    setPage(0);
    setMessages([]);
    setPatch(null);
  }, [id]);
  useEffect(() => {
    if (!id) return;
    let ignore = false;
    invoke<Message[]>("history", { id })
      .then((rows) => {
        if (ignore) return;
        setMessages((old) => [
          ...old.filter((m) => rows.length === 60 && m.id < rows.at(-1)!.id),
          ...rows.reverse(),
        ]);
        setPage(rows.length === 60 ? rows[0].id : 0);
      })
      .catch((e) => fail(String(e)));
    return () => {
      ignore = true;
    };
  }, [id, data]);
  useEffect(() => {
    if (feed.current) feed.current.scrollTop = feed.current.scrollHeight;
  }, [messages.at(-1)?.id, id, req && req.key]);
  const pick = () => open("Add project");
  const startProject = async (path: string) => {
    await refresh();
    change(path);
    open("New task");
  };
  const add = (source: string, name: string, input: string) =>
    perform(async () => {
      const result = await invoke<{ path: string; files?: string[] } | null>(
        "add_project",
        { source, name, input },
      );
      if (!result) return;
      if (result.files) {
        setCandidate({ path: result.path, files: result.files });
        open("Initialize project?");
      } else await startProject(result.path);
    });
  const review = () =>
    perform(async () => {
      const diff = await invoke<Preview>("changes", { id });
      setPatch(diff);
    });
  const run = () =>
    perform(async () => {
      await invoke("run_task", { id, prompt: pending, action: actionId() });
      setDraft("");
      setPatch(null);
      close();
    });
  const send = () => {
    if (canSend && draft.trim()) {
      setPending(draft.trim());
      open("Run with Codex?");
    }
  };
  const errorBox = error && (
    <div className="error alert" role="alert">
      <span>{error}</span>
      <button aria-label="Dismiss" className="ic push" onClick={() => fail("")}>
        <IconX />
      </button>
    </div>
  );
  const row = (t: Task) => (
    <button
      disabled={busy}
      key={t.id}
      className="item list-group-item"
      aria-current={id === t.id}
      title={t.title}
      onClick={() => change(t.repo, t.id)}
    >
      <Status t={t} />
      <span className="grow">
        <span className="clip">{t.title}</span>
        <span className="caption">
          {t.status} · {filter || modal ? folder(t.repo) : "Codex"}
        </span>
      </span>
    </button>
  );
  return (
    <>
      <aside hidden={focusMode}>
        <header data-tauri-drag-region>
          <div className="brand" data-tauri-drag-region>
            <IconWaveform className="mark" />
            Cadence
          </div>
          <button
            title="Hide sidebar"
            className="ic push"
            onClick={() => focus(true)}
          >
            <IconLayoutSidebar />
          </button>
        </header>
        <div className="menu nav">
          <button
            className="new"
            onClick={() =>
              project
                ? open("New task")
                : data.projects.length
                  ? open("Projects")
                  : pick()
            }
            disabled={busy}
          >
            <IconEdit />
            New task<kbd>⌘ N</kbd>
          </button>
          <button className="muted" onClick={() => open("Search tasks")}>
            <IconSearch />
            Search<kbd>⌘ K</kbd>
          </button>
          <button aria-pressed={filter} onClick={() => setFilter(!filter)}>
            <IconInbox />
            Needs you
            <span className="count badge">
              {data.tasks.filter(needs).length}
            </span>
          </button>
        </div>
        <div className="line group">
          <button
            className="grow"
            aria-label="Switch project"
            title={(project || "Projects") + " · ⌘P"}
            onClick={() => open("Projects")}
          >
            <IconFolder />
            <span className="clip">
              {filter ? "All projects" : folder(project) || "No project"}
            </span>
            <IconChevronDown />
          </button>
          <button title="Add project" className="ic" onClick={pick}>
            <IconFolderPlus />
          </button>
        </div>
        <div className="items list-group">
          {visible.map(row)}
          {!visible.length && (
            <p className="hint">
              {filter
                ? "Nothing needs attention."
                : project
                  ? "Create your first task."
                  : "Add or choose a project."}
            </p>
          )}
        </div>
        {!focusMode && !modal && (
          <Usage data={data} task={task} open={open} refresh={refresh} />
        )}
      </aside>
      <div className="column grow">
        <header data-tauri-drag-region>
          {focusMode && (
            <button
              title="Show sidebar"
              className="ic reveal"
              onClick={() => focus(false)}
            >
              <IconLayoutSidebar />
            </button>
          )}
          {task && (
            <>
              <span className="headTitle clip">{task.title}</span>
              <span className="tag">
                <Status t={task} />
                {task.status}
              </span>
            </>
          )}
          <div className="grow" data-tauri-drag-region />
          {task && (
            <>
              <button
                className="changes"
                disabled={busy || active(task)}
                onClick={review}
              >
                <IconGitCompare />
                Changes
              </button>
              <button
                className="ic"
                title="Task actions"
                onClick={() => open("Task actions")}
              >
                <IconDots />
              </button>
            </>
          )}
        </header>
        {!modal && errorBox}
        {!task ? (
          <div className="welcome">
            <IconWaveform className="mark" />
            <h1>
              {project
                ? "Start your first task"
                : data.projects.length
                  ? "Choose a project"
                  : "Open your first project"}
            </h1>
            <p>
              {project
                ? "Each task in " +
                  folder(project) +
                  " starts on its own branch."
                : data.projects.length
                  ? "Switch projects with ⌘P. Tasks in other projects keep running."
                  : "Create a project, open a local folder or clone a trusted repository."}
            </p>
            <button
              className="btn primary"
              disabled={busy}
              onClick={() =>
                project
                  ? open("New task")
                  : data.projects.length
                    ? open("Projects")
                    : pick()
              }
            >
              {project ? <IconPlus /> : <IconFolderPlus />}
              {project
                ? "New task"
                : data.projects.length
                  ? "Choose project"
                  : "Add project"}
            </button>
            <button
              className="tag"
              onClick={() => open("Provider and privacy")}
            >
              <IconLock />
              Local history · No Cadence analytics
            </button>
          </div>
        ) : patch !== null ? (
          <div className="column grow diff">
            <div className="line info">
              <IconGitBranch />
              <span className="clip" title={task.repo}>
                {patch.result
                  ? "Preview on"
                  : "Task changes · cannot merge into"}{" "}
                <strong>{patch.target}</strong> · {patch.tip.slice(0, 8)}
              </span>
              {patch.reviewed && (
                <span className="green">
                  Reviewed · {patch.key.slice(0, 10)}
                </span>
              )}
              <button
                title="Refresh changes"
                className="ic push"
                onClick={review}
              >
                <IconRefresh />
              </button>
              <button
                title="Close changes"
                className="ic"
                onClick={() => setPatch(null)}
              >
                <IconX />
              </button>
            </div>
            <div className="code">
              {patch.patch ? (
                <div className="lines">
                  {patch.patch.split("\n").map((line, n) => (
                    <div
                      className={
                        "ln " +
                        (line.startsWith("+")
                          ? "newline"
                          : line.startsWith("-")
                            ? "removed"
                            : line.startsWith("@@")
                              ? "hunk"
                              : "")
                      }
                      key={n}
                    >
                      {line || " "}
                    </div>
                  ))}
                </div>
              ) : (
                <p className="hint">No pending changes for this target.</p>
              )}
            </div>
            <div className="bottom">
              {patch.blocked && (
                <div role="alert" className="amber reviewNote">
                  {patch.blocked}
                </div>
              )}
              {patch.patch && !patch.blocked && (
                <div className="small">
                  Includes new files. Check for secrets before sharing or
                  applying.
                </div>
              )}
              <div className="reviewActions">
                <button className="btn" onClick={() => setPatch(null)}>
                  Back to task
                </button>
                {patch.patch && !patch.blocked && (
                  <>
                    <button
                      className="btn push"
                      disabled={!canSend || busy}
                      onClick={() => open("Ask reviewer?")}
                    >
                      <IconShieldCheck />
                      Ask reviewer
                    </button>
                    <button
                      className="btn primary"
                      disabled={
                        busy ||
                        active(task) ||
                        task.status === "Check workspace"
                      }
                      onClick={() => open("Apply locally?")}
                    >
                      Apply locally
                    </button>
                  </>
                )}
              </div>
            </div>
          </div>
        ) : (
          <>
            <div className="scroll feed" ref={feed}>
              <div className="measure">
                {page > 0 && (
                  <button
                    className="btn"
                    onClick={() =>
                      perform(async () => {
                        const rows = await invoke<Message[]>("history", {
                          id,
                          before: messages[0].id,
                        });
                        setMessages([...rows.reverse(), ...messages]);
                        setPage(rows.length === 60 ? rows[0].id : 0);
                      })
                    }
                  >
                    Older messages
                  </button>
                )}
                {messages.length === 0 && task.status === "Ready" && (
                  <div className="ready">
                    <IconGitBranch className="accent" />
                    <b>Ready in {folder(task.repo)}</b>
                    <p>
                      Start from commit <code>{task.base.slice(0, 8)}</code>.
                      Your original checkout stays untouched.
                    </p>
                    <button
                      className="btn"
                      onClick={() => {
                        setDraft(task.title);
                        editor.current?.focus();
                      }}
                    >
                      Use task name as prompt <IconArrowRight />
                    </button>
                  </div>
                )}
                <Conversation messages={messages} />
                {task.status === "Check workspace" && (
                  <p className="error">
                    Cadence cannot confirm ownership. This task is locked
                    against a second launch. Check the worktree and running
                    processes.
                  </p>
                )}
                {req && (
                  <div className="request alert">
                    <b className="amber">Allow this command once?</b>
                    <pre className="command">{req.command}</pre>
                    <p>{req.reason}</p>
                    <p className="small">
                      {req.cwd} · May affect files outside this worktree.
                    </p>
                    <div className="actions">
                      {[false, true].map((allow) => (
                        <button
                          key={String(allow)}
                          className={"btn " + (allow ? "primary" : "")}
                          disabled={busy}
                          onClick={() =>
                            perform(() =>
                              invoke("respond", { id, key: req.key, allow }),
                            )
                          }
                        >
                          {allow && <IconCheck />}
                          {allow ? "Allow once" : "Deny"}
                        </button>
                      ))}
                    </div>
                  </div>
                )}
                {task.status === "Finished" && (
                  <button className="btn primary" onClick={review}>
                    <IconGitCompare />
                    Review changes
                  </button>
                )}
              </div>
            </div>
            <div className="composer">
              <div className="measure">
                {data.error && <p className="amber small">{data.error}</p>}
                {info.atCap && (
                  <p className="amber">
                    Task limit reached. New turns are paused.
                  </p>
                )}
                <div className="box">
                  <textarea
                    className="form-control"
                    ref={editor}
                    aria-label="Message Codex"
                    value={draft}
                    maxLength={16000}
                    placeholder="Ask Codex to make a change…"
                    onChange={(e) => {
                      const text = e.target.value;
                      setDraft(text);
                      invoke("draft", { id, text }).catch((e) =>
                        fail(String(e)),
                      );
                    }}
                    onKeyDown={(e) => {
                      if (
                        e.key === "Enter" &&
                        !e.shiftKey &&
                        !e.nativeEvent.isComposing
                      ) {
                        e.preventDefault();
                        send();
                      }
                    }}
                  />
                  <div className="tools">
                    <button onClick={() => open("Provider and privacy")}>
                      <IconBrandOpenai />
                      Codex
                    </button>
                    <button
                      className="muted"
                      onClick={() => open("Provider and privacy")}
                    >
                      <IconShieldCheck />
                      Supervised
                    </button>
                    {active(task) ? (
                      <button
                        className="btn push stop"
                        key="stop"
                        onClick={() => perform(() => invoke("stop", { id }))}
                      >
                        <IconSquare />
                        Stop
                      </button>
                    ) : (
                      <button
                        className="primary push send"
                        key="send"
                        aria-label="Review before sending"
                        disabled={!canSend || busy || !draft.trim()}
                        onClick={send}
                      >
                        <IconArrowUp />
                      </button>
                    )}
                  </div>
                </div>
                <div className="foot">
                  <IconGitBranch />
                  <span className="clip" title={"cadence/" + id}>
                    cadence/{id.slice(0, 8)} · {task.base.slice(0, 8)}
                  </span>
                  <span className="push" />
                  {focusMode ? (
                    <button
                      className="line small"
                      onClick={() => open("Task usage")}
                    >
                      <IconGauge />
                      {info.percent === null
                        ? fmt(task.tokens)
                        : info.percent + "%"}{" "}
                      tokens
                    </button>
                  ) : (
                    <>
                      <IconLock />
                      Isolated worktree
                    </>
                  )}
                </div>
              </div>
            </div>
          </>
        )}
      </div>
      {(info?.warn || warning) && (
        <div id="notice" className="alert" role="status">
          <div className="line amber">
            <b>
              {warning
                ? warning.used === 100
                  ? "Codex limit reached"
                  : "Low Codex allowance"
                : "Low task budget"}
            </b>
            <button
              className="ic"
              aria-label="Dismiss warning"
              onClick={dismissWarning}
            >
              <IconX />
            </button>
          </div>
          <p>
            {warning ? (
              <>
                {100 - warning.used}% left · {quotaWindow(warning)} window
                <br />
                Resets {new Date(warning.reset * 1000).toLocaleString()}
              </>
            ) : (
              fmt(info.remaining) + " tokens left"
            )}
          </p>
          <button
            className="accent"
            onClick={() => {
              open("Task usage");
              dismissWarning();
            }}
          >
            View usage <IconArrowRight />
          </button>
        </div>
      )}
      {modal && (
        <Modal key={modal} title={modal} close={close} busy={busy}>
          {modal === "Parallel tasks" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const limit = Number(
                  new FormData(e.currentTarget).get("limit"),
                );
                perform(async () => {
                  await invoke("set_concurrency", { limit });
                  close();
                });
              }}
            >
              <p>
                Each running builder or reviewer occupies one slot across all
                projects, including while waiting for approval. Other tasks
                queue in order.
              </p>
              <label>
                Maximum concurrent agents
                <input
                  className="form-control"
                  name="limit"
                  type="number"
                  required
                  min={1}
                  max={10}
                  defaultValue={data.concurrency}
                />
              </label>
              {data.tasks.some(active) && (
                <p>Change this limit when all tasks are idle.</p>
              )}
              <button
                disabled={busy || data.tasks.some(active)}
                className="btn primary"
              >
                Save limit
              </button>
            </form>
          )}
          {modal === "Apply locally?" && patch && (
            <>
              <p>
                Create one local commit on <b>{patch.target}</b> at{" "}
                {patch.tip.slice(0, 8)} in {task.repo}? This updates the
                original checkout. Nothing is pushed.
              </p>
              <p>Commit message · {task.title}</p>
              <button
                className="btn primary"
                disabled={busy}
                onClick={() =>
                  perform(async () => {
                    await invoke("apply_changes", { id, key: patch.key });
                    setPatch(null);
                    close();
                  })
                }
              >
                Apply to {patch.target}
              </button>
            </>
          )}
          {modal === "Ask reviewer?" && patch && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const goal = String(
                  new FormData(e.currentTarget).get("goal"),
                ).trim();
                perform(async () => {
                  await invoke("run_task", {
                    id,
                    action: actionId(),
                    prompt: goal,
                    reviewKey: patch.key,
                  });
                  setPatch(null);
                  close();
                });
              }}
            >
              <p>
                Send the displayed patch, including new files, and this goal to
                a fresh read-only Codex session? The review counts toward your
                task budget and may incur charges.
              </p>
              <label>
                Review goal
                <input
                  name="goal"
                  className="form-control"
                  required
                  defaultValue={task.title}
                />
              </label>
              <button className="btn primary" disabled={busy || !canSend}>
                Send patch for review
              </button>
            </form>
          )}
          {modal === "Task actions" && task && (
            <div className="taskActions">
              <p>
                {task.title} · {folder(task.repo)} · {task.base.slice(0, 8)}
              </p>
              <button
                onClick={() => {
                  close();
                  perform(() => invoke("inspect", { id, terminal: true }));
                }}
              >
                <IconTerminal2 />
                Open in Terminal
              </button>
              <button onClick={() => open("Task usage")}>
                <IconGauge />
                Token budget
              </button>
              <button onClick={() => open("Provider and privacy")}>
                <IconInfoCircle />
                Provider and privacy
              </button>
              <button
                className="red"
                disabled={active(task)}
                onClick={() => open("Clear conversation?")}
              >
                <IconTrash />
                Clear local conversation
              </button>
            </div>
          )}
          {modal === "Initialize project?" && candidate && (
            <>
              <p>{candidate.path}</p>
              <p>
                This folder has no Git repository. Cadence can initialize{" "}
                <b>main</b> and make a local first commit with the current
                contents of these {candidate.files.length} files. Nothing will
                be pushed.
              </p>
              <pre className="command">
                {candidate.files.join("\n") || "Empty first commit"}
              </pre>
              <p>
                Check for secrets. To exclude files, cancel, update .gitignore
                and choose the folder again.
              </p>
              <div className="line">
                <button className="btn" disabled={busy} onClick={close}>
                  Cancel
                </button>
                <button
                  className="btn primary push"
                  disabled={busy}
                  onClick={() =>
                    perform(async () => {
                      await invoke("initialize_project", {
                        path: candidate.path,
                      });
                      await startProject(candidate.path);
                    })
                  }
                >
                  Initialize &amp; commit locally
                </button>
              </div>
            </>
          )}
          {(modal === "Projects" || modal === "Add project") && (
            <Projects
              adding={modal === "Add project"}
              projects={data.projects}
              current={project}
              busy={busy}
              choose={(path) => change(path)}
              add={add}
              toggle={() => {
                fail("");
                open(modal === "Projects" ? "Add project" : "Projects");
              }}
            />
          )}
          {modal === "Search tasks" && (
            <>
              <input
                className="form-control"
                autoFocus
                placeholder="Search titles, projects and messages"
                value={search}
                onChange={(e) => query(e.target.value)}
              />
              <div className="items list-group">
                {data.tasks
                  .filter(
                    (t) =>
                      matches.includes(t.id) ||
                      (t.title + " " + t.repo)
                        .toLowerCase()
                        .includes(search.toLowerCase()),
                  )
                  .map(row)}
              </div>
            </>
          )}
          {modal === "New task" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const form = new FormData(e.currentTarget);
                const title = String(form.get("title") ?? "").trim();
                const path = String(form.get("project"));
                if (!title) return;
                perform(async () => {
                  const key = await invoke<string>("create_task", {
                    repo: path,
                    id: actionId(),
                    title,
                    budget: limit,
                  });
                  setFilter(false);
                  setLimit(0);
                  change(path, key);
                });
              }}
            >
              <label>
                Project
                <select name="project" defaultValue={project} required>
                  {data.projects.map((path) => (
                    <option key={path} value={path}>
                      {folder(path)} · {path}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                Task name
                <input
                  className="form-control"
                  autoFocus
                  name="title"
                  maxLength={120}
                  placeholder="Retry failed requests"
                  required
                />
              </label>
              <label>
                Token limit · 0 for no limit
                <input
                  className="form-control"
                  type="number"
                  min={0}
                  max={1000000000}
                  value={limit}
                  onChange={(e) => setLimit(Number(e.target.value))}
                />
              </label>
              <p>
                Creates a worktree from the current commit. No agent starts
                until you send a message.
              </p>
              <button className="btn primary" disabled={busy}>
                <IconPlus />
                {busy ? "Creating…" : "Create task"}
              </button>
            </form>
          )}
          {modal === "Task usage" && task && (
            <>
              <p>{task.title}</p>
              <Meter task={task} />
              <p>
                {fmt(task.tokens)} tokens reported
                {task.budget ? " of " + fmt(task.budget) : " · No task limit"}.
                Account quotas and context windows are separate.
              </p>
              <p>Estimated cost · Unknown</p>
              <b>Codex account</b>
              {quotas.length ? (
                quotas.map((q) => (
                  <p key={q.id}>
                    {q.name} · {quotaWindow(q)} window · {100 - q.used}% left
                    <br />
                    Resets {new Date(q.reset * 1000).toLocaleString()}
                  </p>
                ))
              ) : (
                <p>No current allowance reported.</p>
              )}
              <p className="small">Based on the last provider update.</p>
              <p>
                Warn at 90%. New turns pause at the limit. A running turn can
                exceed it.
              </p>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  const budget = Number(
                    new FormData(e.currentTarget).get("budget"),
                  );
                  perform(async () => {
                    await invoke("set_limit", { id, budget });
                    close();
                  });
                }}
              >
                <label>
                  Task token limit · 0 for no limit
                  <input
                    name="budget"
                    className="form-control"
                    type="number"
                    min={0}
                    max={1000000000}
                    defaultValue={task.budget}
                    required
                  />
                </label>
                <button disabled={busy} className="btn primary">
                  Save limit
                </button>
              </form>
            </>
          )}
          {modal === "Run with Codex?" && (
            <>
              <p>
                Send this prompt and relevant project context to Codex for{" "}
                {folder(task.repo)}? Your signed-in account may incur charges.
              </p>
              <pre className="command">{pending}</pre>
              <p>
                Codex can edit this worktree. Escalated commands require
                permission. Worktrees do not isolate all local data.
              </p>
              <button className="btn primary" disabled={busy} onClick={run}>
                Send to Codex
              </button>
            </>
          )}
          {modal === "Clear conversation?" && (
            <>
              <p>
                Remove local messages and the draft, then start with a fresh
                session. The worktree, branch, usage and provider history
                remain.
              </p>
              <button
                className="btn red"
                onClick={() =>
                  perform(async () => {
                    await invoke("erase", { id });
                    setPatch(null);
                    setDraft("");
                    setMessages([]);
                    close();
                  })
                }
              >
                Clear local history
              </button>
            </>
          )}
          {modal === "Provider and privacy" && (
            <>
              <p>
                {data.error ||
                  "Codex " +
                    data.provider +
                    " · Local exporter check passed for this executable."}
              </p>
              <p>
                Cadence stores history in local SQLite and sends no analytics.
                Codex receives your requests and project context. Built-in
                analytics and OTLP exporters are disabled at launch. Other
                provider traffic can still occur.
              </p>
              <p>
                Supervised workspace writes · Network restricted for sandboxed
                commands · {data.concurrency} concurrent agent slots
              </p>
              <p>
                Close the window during a run to keep working in the menu bar.
              </p>
            </>
          )}
          {errorBox}
        </Modal>
      )}
    </>
  );
}
createRoot(document.getElementById("app")!).render(<App />);
