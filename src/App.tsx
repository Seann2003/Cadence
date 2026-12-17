import { CodeProgress } from "./CodeProgress";
import { AgentSetup } from "./AgentSetup";
import { AgentUpdates } from "./AgentUpdates";
import { useVoice } from "./Voice";
import "./workspaceTools.css";
import { Dropdown } from "./Dropdown";
import {
  useEffect,
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  IconWaveform,
  IconRobot,
  IconMessages,
  IconListDetails,
  IconEdit,
  IconFolderPlus,
  IconFolder,
  IconChevronDown,
  IconSearch,
  IconFilter,
  IconCheck,
  IconAlertCircle,
  IconLoader2,
  IconClock,
  IconCircleCheck,
  IconPaperclip,
  IconCode,
  IconDownload,
  IconSettings,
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
  IconLayoutSidebar,
} from "@tabler/icons-react";
import {
  active,
  needs,
  folder,
  usage,
  type Task,
  type Scope,
  type SidebarData,
  type Entry,
  type ExternalSession,
  type Preview,
  quotaWindow,
  allowanceWarning,
  type Snapshot,
  type Policy,
  providerName,
  newProvider,
  NEW_CHAT,
  loadView,
  saveView,
  type SidebarView,
  type Message,
} from "./model";
import { Permissions, ProjectSettings, modeDetails } from "./Settings";
import { Usage } from "./Usage";
import { Projects } from "./Projects";
import { ChatSummary } from "./Summary";
import { EditGroup, MoveToGroup, SidebarProjects } from "./SidebarView";
import { AgentActivity } from "./AgentActivity";
import { TaskMessages, address } from "./TaskMessages";
import {
  WorkflowPicker,
  GuideEditor,
  BriefEditor,
  Checks,
  CheckResult,
  Timings,
} from "./WorkflowControls";
import {
  modes,
  defaultMode,
  emptyContext,
  repairBrief,
  type Evidence,
  type Check,
  type Engineering,
} from "./engineering";
import { Conversation } from "./Conversation";
import { useInbox, InboxButtons, WorkspaceInbox, type Source } from "./Inbox";
import { GitDock, Repository, type Tab } from "./Repository";
import { Diff } from "./Diff";
import "./graphite.css";
import { SessionRow, TaskList, entryKey } from "./Sidebar";
import { ModelPicker, modelLabel } from "./ModelPicker";
import { Privacy } from "./Privacy";
import { Metering, ContextWarning } from "./Metering";

// macOS WebViews may not expose randomUUID for a custom URL scheme.
const setupSeen = "cadence.agentSetupSeen";
const lastAgent = "cadence.lastAgent";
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
  git_projects: [],
  selected: null,
  concurrency: 2,
  slots: { used: 0, detached: 0, uncertain: 0 },
  checking: false,
  quotas: [],
  resets: null,
  providers: [],
  policies: {},
  approvals: {},
};
const fmt = (n: number | null) => (n === null ? "Unknown" : n.toLocaleString());
function Status({ t }: { t: Task }) {
  if (needs(t)) return <IconAlertCircle className="amber" />;
  if (t.status === "Queued") return <IconClock className="muted" />;
  if (active(t)) return <IconLoader2 className="blue" />;
  return t.status === "Finished" ? (
    <IconCircleCheck className="green" />
  ) : !t.branch ? (
    <IconFolder className="muted" />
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
      ?.querySelector<HTMLInputElement>(
        "input:not([type=hidden]):not([aria-hidden=true])",
      )
      ?.focus();
  }, []);
  return (
    <dialog
      ref={dialog}
      className="modal-content"
      aria-label={title}
      onKeyDownCapture={(e) => {
        // Escape should dismiss the open menu before the native dialog.
        if (
          e.key === "Escape" &&
          e.currentTarget.querySelector(".dropdownPanel[data-open]")
        )
          e.preventDefault();
      }}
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
    [scope, setScope] = useState<Scope>("all");
  const [sidebar, setSidebar] = useState<SidebarData>({
    enabled: false,
    groups: {},
    sessions: [],
    warnings: [],
  });
  const [external, setExternal] = useState<ExternalSession>();
  const [view, setView] = useState(loadView);
  const updateView = (next: SidebarView) => {
    saveView(next);
    setView(next);
  };
  // The chat or custom group a sidebar dialog is acting on.
  const [grouping, setGrouping] = useState("");
  const scanNumber = useRef(0);
  const drafts = useRef(new Map<string, string>());
  const [permissionsOpen, showPermissions] = useState(false);
  const [modal, open] = useState(""),
    [error, fail] = useState(""),
    [busy, setBusy] = useState(false),
    [search, query] = useState("");
  const [patch, setPatch] = useState<Preview | null>(null),
    [matches, setMatches] = useState<string[]>([]),
    [messages, setMessages] = useState<Message[]>([]),
    [draft, setDraft] = useState("");
  const [pending, setPending] = useState(""),
    [pages, setPages] = useState<number[]>([]),
    [hasOlder, older] = useState(false);
  const [gitTab, setGitTab] = useState<Tab>("Changes");
  const [focusMode, focus] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null),
    feed = useRef<HTMLDivElement>(null),
    loading = useRef(false);
  const project = repo ?? data.selected ?? data.projects[0] ?? "";
  const gitProject = data.git_projects.includes(project);
  const inWorkspace = modal === "Pull requests" || modal === "Issues";
  const inbox = useInbox(gitProject ? project : "", gitProject && inWorkspace);
  const limitsLocked = data.slots.used > 0 || data.tasks.some(active);
  const here = data.tasks.filter((t) => t.repo === project);
  const task = here.find((t) => t.id === selected) ?? here[0];
  const id = task?.id;
  const [preference, chooseMode] = useState<Engineering>();
  const engineering = preference ?? defaultMode(draft);
  const [sendingMode, setSendingMode] = useState<Engineering>("Build");
  const [context, setContext] = useState(emptyContext);
  const [evidence, setEvidence] = useState<Evidence>({});
  const [repair, setRepair] = useState<Check>();
  const promptRef = useRef<HTMLTextAreaElement>(null);
  const currentId = useRef(id);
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
  const [settings, setSettings] = useState<Policy>();
  const policy = data.policies?.[project];
  const gitTask = gitProject && task?.local === false;
  const unavailable = !gitProject && task?.local === false;
  const harness = data.providers.find((h) => h.id === task?.provider);
  const provider = providerName(task?.provider);
  const processBlocked = ["Check workspace", "Detached"].includes(task?.status);
  const locked = unavailable || processBlocked;
  const [reviewer, setReviewer] = useState("");
  const receiver = reviewer || task?.provider;
  const recipient = data.providers.find((h) => h.id === receiver);
  const receiverReady = recipient?.version;
  const receiverNeedsTrust = recipient?.needsGrant && !policy?.claude_trusted;
  const needsTrust = harness?.needsGrant && !policy?.claude_trusted;
  const unsupportedMode = harness && !harness.modes.includes(task.mode);
  const setup =
    gitTask && (task.setup_pending || task.cleaned) && policy?.setup;
  const providerError =
    harness?.error ||
    (unsupportedMode
      ? "Use the shield to choose a supported permission mode for " +
        provider +
        "."
      : null);
  const projectSettings = () =>
    perform(async () => {
      setSettings(await invoke<Policy>("project_policy", { repo: project }));
      open("Project settings");
    });
  const [expectedTurn, setExpectedTurn] = useState("");
  const steerKey =
    task?.status === "Running" && !info?.atCap && !data.meters?.[id]?.at_cap
      ? data.steering?.[id]
      : undefined;
  const canSend =
    !!task &&
    !active(task) &&
    !info.atCap &&
    !data.meters?.[id]?.at_cap &&
    !locked &&
    task.status !== "Preparing" &&
    !!harness?.version &&
    !unsupportedMode;
  const req = id && data.approvals[id]?.[0];
  const attention = data.tasks.filter(needs).length;
  async function scan(enabled?: boolean) {
    const n = ++scanNumber.current;
    const result = await invoke<SidebarData>("sidebar", { enabled });
    if (n === scanNumber.current) setSidebar(result);
  }
  const projectPaths = data === initial ? null : JSON.stringify(data.projects);
  useEffect(() => {
    if (projectPaths) scan().catch((e) => fail(String(e)));
  }, [projectPaths]);
  useEffect(() => {
    const reload = () => {
      if (loading.current) return;
      refresh().catch((e) => fail(String(e)));
      if (sidebar.enabled) scan().catch((e) => fail(String(e)));
    };
    window.addEventListener("focus", reload);
    return () => window.removeEventListener("focus", reload);
  }, [sidebar.enabled]);
  const firstSnapshot = useRef(true);
  useEffect(() => {
    if (data === initial || !firstSnapshot.current) return;
    firstSnapshot.current = false;
    if (!data.projects.length && !modal && !localStorage.getItem(setupSeen))
      open("Agent setup");
  }, [data, modal]);
  const close = () => {
    if (modal === "Agent setup") localStorage.setItem(setupSeen, "1");
    setAllowAgents(false);
    setRepair(undefined);
    setExternal(undefined);
    setGrouping("");
    setReviewer("");
    open("");
    query("");
    fail("");
  };
  useLayoutEffect(() => {
    if (!gitProject && (inWorkspace || modal === "Git & GitHub")) close();
    if (
      unavailable &&
      (modal === "Run with " + provider + "?" || modal === "Project guide")
    )
      close();
    if (!gitTask) {
      setPatch(null);
      if (
        [
          "Apply locally?",
          "Ask reviewer?",
          "Retry setup?",
          "Run checks",
        ].includes(modal)
      )
        close();
    }
  }, [gitProject, gitTask, unavailable, provider, modal]);
  const change = (path: string, key = "") => {
    setRepo(path);
    invoke("select_project", { repo: path })
      .then(refresh)
      .catch((e) => fail(String(e)));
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
        if (project) newChat(project);
        else open("New chat in");
      }
    }
    window.addEventListener("keydown", keyboard);
    return () => window.removeEventListener("keydown", keyboard);
  }, [modal, project, id, info?.warn, warning, busy, data]);
  useLayoutEffect(() => {
    if (currentId.current !== id && modal === "Allow full access?") close();
    currentId.current = id;
    showPermissions(false);
    setRepair(undefined);
    setContext(emptyContext);
    setEvidence({});
    const saved = localStorage.getItem("engineering:" + id);
    chooseMode(modes.find((m) => m === saved));
    setDraft(drafts.current.get(id) ?? task?.draft ?? "");
    setPages([]);
    older(false);
    setMessages([]);
    setPatch(null);
  }, [id]);
  useEffect(() => {
    if (!id || active(task)) return;
    let ignore = false;
    invoke<Evidence>("task_evidence", { id })
      .then((e) => {
        if (!ignore) setEvidence(e);
      })
      .catch((e) => {
        if (!ignore) fail(String(e));
      });
    return () => {
      ignore = true;
    };
  }, [id, task?.status, task?.last_message_id]);
  // Keep one page of bodies mounted. Numeric cursors let readers return to
  // newer pages without retaining the entire transcript in the webview.
  const before = pages.at(-1);
  const latest = task?.last_message_id;
  const historyVersion = before && latest != null ? before : latest;
  useEffect(() => {
    if (!id || historyVersion === null) {
      setMessages([]);
      older(false);
      return;
    }
    let ignore = false;
    invoke<Message[]>("history", { id, before })
      .then((rows) => {
        if (ignore) return;
        older(rows.length > 60);
        setMessages(rows.slice(0, 60).reverse());
      })
      .catch((e) => {
        if (!ignore) fail(String(e));
      });
    return () => {
      ignore = true;
    };
  }, [id, before, historyVersion, data.sending?.[id]]);
  useEffect(() => {
    if (feed.current)
      feed.current.scrollTop = before ? 0 : feed.current.scrollHeight;
  }, [messages.at(-1)?.id, id, req && req.key, patch]);
  const liveText = data.previews?.[id];
  useLayoutEffect(() => {
    const el = feed.current;
    if (
      el &&
      liveText &&
      !before &&
      el.scrollHeight - el.scrollTop - el.clientHeight < 100
    )
      el.scrollTop = el.scrollHeight;
  }, [liveText, before]);
  const rendered = messages.at(-1)?.id;
  useEffect(() => {
    if (
      !task?.unread ||
      !id ||
      !latest ||
      rendered !== latest ||
      before ||
      patch ||
      modal
    )
      return;
    const read = () => {
      if (document.hasFocus() && !document.hidden) {
        invoke("mark_read", { id, latest })
          .then(refresh)
          .catch((e) => fail(String(e)));
      }
    };
    read();
    window.addEventListener("focus", read);
    return () => window.removeEventListener("focus", read);
  }, [id, task?.unread, latest, rendered, before, patch, modal]);
  const paging = (hasOlder || before) && (
    <div className="line paging">
      {hasOlder && messages.length > 0 && (
        <button
          className="btn"
          onClick={() => setPages((old) => [...old, messages[0].id])}
        >
          Older messages
        </button>
      )}
      {before && (
        <button
          className="btn"
          onClick={() => setPages((old) => old.slice(0, -1))}
        >
          Newer messages
        </button>
      )}
      {pages.length > 1 && (
        <button className="btn" onClick={() => setPages([])}>
          Latest
        </button>
      )}
    </div>
  );
  const pick = () => open("Add project");
  // Like T3 Code: a new chat opens straight away with the agent you used last.
  // Agent, model and permissions stay changeable in the composer until the
  // first message, which also names the chat.
  const createChat = async (path: string, from?: Source, snapshot = data) => {
    const local = !snapshot.git_projects.includes(path);
    const empty =
      !from &&
      snapshot.tasks.find(
        (t) =>
          t.repo === path &&
          t.local === local &&
          t.title === NEW_CHAT &&
          t.status === "Ready" &&
          t.last_message_id === null,
      );
    if (view.projects && !view.projects.includes(path))
      updateView({ ...view, projects: [...view.projects, path] });
    if (empty) return change(path, empty.id);
    const provider =
      task?.provider ??
      newProvider(snapshot.providers, localStorage.getItem(lastAgent));
    if (!provider) throw new Error("Agent list is unavailable.");
    const key = await invoke<string>(from ? "github_task" : "create_task", {
      ...(from && {
        root: from.root,
        origin: from.origin,
        pull: from.pull,
        number: from.number,
      }),
      task: {
        repo: path,
        provider,
        mode: null,
        id: actionId(),
        title: from
          ? ("#" + from.number + " " + from.title).slice(0, 120)
          : NEW_CHAT,
        budget: 0,
      },
    });
    if (scope === "needs") setScope("all");
    change(path, key);
  };
  const newChat = (path: string, from?: Source) =>
    perform(() => createChat(path, from));
  const add = (source: string, name: string, input: string) =>
    perform(async () => {
      const result = await invoke<{ path: string } | null>("add_project", {
        source,
        name,
        input,
      });
      if (!result) return;
      const snapshot = await invoke<Snapshot>("snapshot");
      setScope("all");
      await createChat(result.path, undefined, snapshot);
    });
  const review = () =>
    perform(async () => {
      const [diff, proof] = await Promise.all([
        invoke<Preview>("changes", { id }),
        invoke<Evidence>("task_evidence", { id }),
      ]);
      if (currentId.current !== id) return;
      setEvidence(proof);
      setPatch(diff);
    });
  const [stopRun, setStopRun] = useState("");
  const [allowAgents, setAllowAgents] = useState(false);
  const helperFields = useRef<HTMLFormElement>(null);
  const prepare = (dialog: string, goal?: string) =>
    perform(async () => {
      const mode = preference ?? defaultMode(goal ?? "");
      const ctx =
        goal && mode === "Quick"
          ? emptyContext
          : await invoke<typeof emptyContext>("project_guide", { id });
      if (currentId.current !== id) return;
      setContext(ctx);
      if (goal) {
        if (goal === draft && editor.current?.value !== goal) return;
        setSendingMode(mode);
        setPending(goal);
      }
      open(dialog);
    });
  const prepareRun = (goal: string) =>
    prepare("Run with " + provider + "?", goal);
  const run = () =>
    perform(async () => {
      const form = helperFields.current;
      if (allowAgents && !form?.reportValidity()) return;
      const values = form && new FormData(form);
      await invoke("run_task", {
        id,
        prompt: promptRef.current?.value ?? pending,
        operation: repair
          ? { kind: "repair", key: repair.key, ticket: repair.ticket }
          : undefined,
        action: actionId(),
        allowAgents: !!harness?.helpers && !repair && allowAgents,
        agentLimits:
          allowAgents && values
            ? {
                helpers: Number(values.get("helpers")),
                tokens: Number(values.get("tokens")),
              }
            : null,
      });
      localStorage.setItem(lastAgent, task.provider);
      if (!repair && pending === draft) {
        drafts.current.delete(id);
        setDraft("");
      }
      setPages([]);
      setPatch(null);
      close();
    });
  const send = () => {
    if (voice.recording) return;
    if (steerKey && draft.trim() && !busy) {
      setPending(draft);
      setExpectedTurn(steerKey);
      open("Steer " + provider + "?");
    } else if (canSend && draft.trim()) {
      prepareRun(draft);
    }
  };
  const editDraft = useCallback(
    (text: string) => {
      drafts.current.set(id, text);
      setDraft(text);
      invoke("draft", { id, text }).catch((e) => fail(String(e)));
    },
    [id],
  );
  const voice = useVoice(
    modal || patch ? "" : id,
    editor,
    editDraft,
    fail,
    busy,
  );
  const appendUpdate = useCallback(
    (value: string) => {
      const text = editor.current?.value ?? "";
      const next = text ? text + "\n\n" + value : value;
      if (next.length > 16000) {
        fail("The combined draft would exceed 16,000 characters.");
        return;
      }
      editDraft(next);
      editor.current?.focus();
    },
    [editDraft],
  );
  useEffect(() => {
    const el = editor.current;
    if (el) {
      el.style.height = "auto";
      el.style.height = el.scrollHeight + "px";
    }
  }, [draft, id, patch]);
  function referenceFile() {
    const el = editor.current;
    perform(async () => {
      const path = await invoke<string | null>("reference_file", { id });
      if (!path || !el || editor.current !== el) return;
      const ref = "@" + (/\s/.test(path) ? JSON.stringify(path) : path) + " ";
      if (el.value.length + ref.length > 16000)
        throw new Error("Message is too long.");
      el.setRangeText(ref, el.selectionStart, el.selectionEnd, "end");
      editDraft(el.value);
      el.focus();
    });
  }
  const modelSummary = task?.model && (
    <p>
      {modelLabel(task)}
      {task.effort ? " · " + task.effort : ""}
      {task.fast ? " · Fast may use more credits" : ""}
    </p>
  );
  const errorBox = error && (
    <div className="error alert" role="alert">
      <span>{error}</span>
      <button aria-label="Dismiss" className="ic push" onClick={() => fail("")}>
        <IconX />
      </button>
    </div>
  );
  const choose = (row: Entry) => {
    if ("status" in row) {
      if (modal) setScope("all");
      change(row.repo, row.id);
    } else {
      setExternal(row);
      open("Resume CLI session?");
    }
  };
  const resume = (session: ExternalSession) =>
    perform(async () => {
      const key = await invoke<string>("resume_session", { session });
      setScope("all");
      change(session.repo, key);
      await scan();
    });
  return (
    <>
      <aside hidden={focusMode}>
        <header data-tauri-drag-region>
          <button
            className="ic push"
            title="Agent setup"
            aria-label="Agent setup"
            onClick={() => open("Agent setup")}
          >
            <IconRobot />
          </button>
          <button
            className="ic"
            title="Agent updates"
            aria-label="Agent updates"
            onClick={() => open("Agent updates")}
          >
            <IconDownload />
          </button>
          <button
            title="Hide sidebar"
            className="ic"
            onClick={() => focus(true)}
          >
            <IconLayoutSidebar />
          </button>
        </header>
        <div className="menu nav">
          <div className="brand" data-tauri-drag-region>
            <IconWaveform className="mark" />
            Cadence
          </div>
          <button
            className="new"
            onClick={() =>
              project
                ? newChat(project)
                : data.projects.length
                  ? open("New chat in")
                  : pick()
            }
            disabled={busy}
          >
            <IconEdit />
            New chat<kbd>⌘ N</kbd>
          </button>
          <button
            className="muted"
            title="Search chats · ⌘K"
            aria-label="Search"
            onClick={() => open("Search tasks")}
          >
            <IconSearch />
            <span>Search</span>
            <kbd>⌘ K</kbd>
          </button>
          <button
            className="muted"
            title="CLI sessions"
            aria-label="CLI sessions"
            onClick={() => open("CLI sessions")}
          >
            <IconTerminal2
              className={
                sidebar.warnings.length
                  ? "amber"
                  : sidebar.enabled
                    ? "accent"
                    : ""
              }
            />
            <span>CLI sessions</span>
            <kbd>
              {sidebar.warnings.length
                ? "!"
                : sidebar.enabled
                  ? sidebar.sessions.length
                  : "Off"}
            </kbd>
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
            <span className="clip">{folder(project) || "No project"}</span>
            <IconChevronDown />
          </button>
          {data.projects.length > 1 && (
            <button
              className="ic"
              aria-pressed={!!view.projects}
              title={
                view.projects
                  ? "Sidebar shows " + view.projects.length + " projects"
                  : "Sidebar shows all projects"
              }
              onClick={() => open("Projects in sidebar")}
            >
              <IconFilter />
            </button>
          )}
          {project && (
            <button
              title="Project settings"
              aria-label="Project settings"
              className="ic"
              disabled={busy}
              onClick={projectSettings}
            >
              <IconSettings />
            </button>
          )}
          <button title="Add project" className="ic" onClick={pick}>
            <IconFolderPlus />
          </button>
        </div>
        <div className="scope" role="group" aria-label="Task filters">
          <button
            aria-pressed={scope === "all"}
            onClick={() => setScope("all")}
          >
            All <span>{data.tasks.length + sidebar.sessions.length}</span>
          </button>
          <button
            aria-pressed={scope === "needs"}
            onClick={() => setScope("needs")}
          >
            Needs you{" "}
            <span className={attention ? "amber" : ""}>{attention}</span>
          </button>
        </div>
        <TaskList
          tasks={data.tasks}
          sidebar={sidebar}
          projects={data.projects}
          view={view}
          scope={scope}
          busy={busy}
          choose={choose}
          selected={id}
          newChat={newChat}
          organize={(t) => {
            setGrouping(t.id);
            open("Move to group");
          }}
          editGroup={(g) => {
            setGrouping(g);
            open("Edit group");
          }}
        />
        {task && !focusMode && (
          <button
            className="progressButton"
            disabled={unavailable}
            onClick={() => open("Code progress")}
          >
            <IconCode /> Code progress
            {active(task) && <small className="push accent">Live</small>}
          </button>
        )}
        {gitProject && !focusMode && (
          <>
            <InboxButtons inbox={inbox} show={open} busy={busy} />
            <GitDock
              key={project + id}
              repo={project}
              task={task?.local ? undefined : task}
              disabled={busy}
              dialog={modal === "Git & GitHub"}
              open={(tab) => {
                setGitTab(tab);
                open("Git & GitHub");
              }}
            />
          </>
        )}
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
              <button
                className="headTitle clip"
                title="Rename chat"
                onClick={() => open("Rename chat")}
              >
                {task.title}
              </button>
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
                className={
                  "ic " +
                  (data.links?.some(([from]) => from === id) ? "accent" : "")
                }
                title="Task messages"
                aria-label="Task messages"
                onClick={() => open("Task messages")}
              >
                <IconMessages />
              </button>
              {task.agent_count > 0 && !modal && (
                <AgentActivity key={task.id} task={task} />
              )}
              <button
                className="headerAction"
                aria-label="Summary"
                title="Summarize what this chat did"
                disabled={!task.last_message_id || !harness?.summaries}
                onClick={() => open("Chat summary")}
              >
                <IconListDetails />
                <span>Summary</span>
              </button>
              {gitTask && (
                <button
                  className="headerAction changes"
                  title="Review changes"
                  aria-label="Changes"
                  disabled={busy || active(task) || locked}
                  onClick={review}
                >
                  <IconGitCompare />
                  <span>Changes</span>
                </button>
              )}
            </>
          )}
        </header>
        {!modal && errorBox}
        {!task ? (
          <div className="welcome">
            <IconWaveform className="mark" />
            <h1>
              {project
                ? "Start your first chat"
                : data.projects.length
                  ? "Choose a project"
                  : "Open your first project"}
            </h1>
            <p>
              {project
                ? !gitProject
                  ? "Tasks work directly in " +
                    folder(project) +
                    ", one at a time."
                  : "Each task in " +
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
                  ? newChat(project)
                  : data.projects.length
                    ? open("New chat in")
                    : pick()
              }
            >
              {project ? <IconPlus /> : <IconFolderPlus />}
              {project
                ? "New chat"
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
        ) : gitTask && patch !== null ? (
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
            <Diff key={patch.key} patch={patch.patch} />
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
              {evidence.last && (
                <CheckResult
                  receipt={evidence.last}
                  patchKey={patch.key}
                  repair={
                    canSend &&
                    !busy &&
                    task.mode !== "read-only" &&
                    !patch.blocked &&
                    patch.patch
                      ? () => {
                          const receipt = evidence.last!;
                          setRepair(receipt);
                          setPending(
                            repairBrief(evidence.goal || task.title, receipt),
                          );
                          open("Run with " + provider + "?");
                        }
                      : undefined
                  }
                />
              )}
              <div className="reviewActions">
                <button className="btn" onClick={() => setPatch(null)}>
                  Back to task
                </button>
                {patch.patch && !patch.blocked && (
                  <>
                    <button
                      className="btn push"
                      disabled={busy || active(task) || locked}
                      onClick={() => prepare("Run checks")}
                    >
                      <IconCheck />
                      {evidence.last?.repair ? "Recheck repair" : "Run checks"}
                    </button>
                    <button
                      className="btn"
                      disabled={
                        busy ||
                        active(task) ||
                        locked ||
                        info.atCap ||
                        data.meters?.[id]?.at_cap
                      }
                      onClick={() => open("Ask reviewer?")}
                    >
                      <IconShieldCheck />
                      Ask reviewer
                    </button>
                    <button
                      className="btn primary"
                      disabled={busy || active(task) || locked}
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
                {paging}
                {!unavailable &&
                  messages.length === 0 &&
                  task.status === "Ready" && (
                    <div className="ready">
                      {!gitTask ? (
                        <IconFolder className="accent" />
                      ) : (
                        <IconGitBranch className="accent" />
                      )}
                      <b>Ready in {folder(task.repo)}</b>
                      <p>
                        {task.local ? (
                          "Changes are made directly in this folder. Only one task can run here at a time."
                        ) : (
                          <>
                            Start from commit{" "}
                            <code>{task.base.slice(0, 8)}</code>. Your original
                            checkout stays untouched.
                          </>
                        )}
                      </p>
                      {task.title !== NEW_CHAT &&
                        !draft &&
                        !voice.recording && (
                          <button
                            className="btn"
                            onClick={() => {
                              editDraft(task.title);
                              editor.current?.focus();
                            }}
                          >
                            Use chat title as prompt <IconArrowRight />
                          </button>
                        )}
                    </div>
                  )}
                {unavailable && (
                  <p role="status">
                    This chat’s workspace is unavailable. Open the project
                    folder again to start a new chat.
                  </p>
                )}
                <Conversation messages={messages} useDraft={appendUpdate} />
                {!before && active(task) && liveText && (
                  <div className="liveAnswer" aria-label="Live response">
                    {liveText}
                  </div>
                )}
                {before && (
                  <button className="btn" onClick={() => setPages([])}>
                    Back to latest
                  </button>
                )}
                {processBlocked && (
                  <div className="request">
                    <p>
                      {task.status === "Detached"
                        ? "The previous process is still running without a connection."
                        : "Process ownership is uncertain. Check the folder and running processes."}{" "}
                      Cadence checks every 30 seconds and blocks duplicate
                      launches.
                    </p>
                    <button
                      className="btn"
                      disabled={busy}
                      onClick={() => perform(() => invoke("recheck"))}
                    >
                      <IconRefresh />
                      Recheck
                    </button>
                    {task.status === "Detached" && task.detached_run && (
                      <button
                        className="btn red"
                        disabled={busy}
                        onClick={() => {
                          setStopRun(task.detached_run!);
                          open("Force stop detached run?");
                        }}
                      >
                        Force stop
                      </button>
                    )}
                  </div>
                )}
                {task.status === "Interrupted" && (
                  <div className="request">
                    <p>
                      {task.has_thread
                        ? "The previous process exited. Review changes before continuing the saved session."
                        : "No saved session is available. Check the folder and send a new prompt to continue."}
                    </p>
                    {task.has_thread && (
                      <button
                        className="btn"
                        disabled={!canSend || busy}
                        onClick={() => {
                          prepareRun(
                            "Check the current workspace and continue the interrupted task from the saved session. Avoid repeating completed work.",
                          );
                        }}
                      >
                        Resume session
                      </button>
                    )}
                  </div>
                )}
                {task.status === "Failed" && setup && (
                  <button
                    className="btn"
                    disabled={busy}
                    onClick={() => open("Retry setup?")}
                  >
                    Retry setup
                  </button>
                )}
                {req && (
                  <div className="request alert">
                    <b className="amber">
                      {harness?.fileApprovals
                        ? "Allow this file change once?"
                        : "Allow this command once?"}
                    </b>
                    {req.agent && (
                      <p>
                        Subagent · <strong>{req.agent}</strong>
                      </p>
                    )}
                    <pre className="command">{req.command}</pre>
                    <p>{req.reason}</p>
                    <p className="small">
                      {req.cwd}
                      {!harness?.fileApprovals &&
                        " · May affect files outside this folder."}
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
                {gitTask &&
                  (task.status === "Finished" ||
                    (!active(task) && !!evidence.last)) && (
                    <button className="btn primary" onClick={review}>
                      <IconGitCompare />
                      Review changes
                    </button>
                  )}
              </div>
            </div>
            <div className="composer">
              <div className="measure">
                {providerError && (
                  <p className="amber small">{providerError}</p>
                )}
                {needsTrust && (
                  <button
                    className="accent"
                    disabled={busy}
                    onClick={projectSettings}
                  >
                    Review Claude access in project settings
                  </button>
                )}
                {info.atCap && (
                  <p className="amber">
                    Task limit reached. New turns are paused.
                  </p>
                )}
                {data.meters?.[id]?.at_cap && (
                  <button className="amber" onClick={() => open("Task usage")}>
                    Spending limit reached · View usage
                  </button>
                )}
                <div className="box">
                  {voice.preview}
                  <textarea
                    className="form-control"
                    ref={editor}
                    aria-label={"Message " + provider}
                    value={draft}
                    maxLength={16000}
                    rows={2}
                    placeholder={
                      steerKey
                        ? "Steer " + provider + " while it works…"
                        : "Ask anything, or reference a file…"
                    }
                    onChange={(e) => editDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (voice.recording && e.key === "Escape") voice.cancel();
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
                    <button
                      className="toolIcon"
                      title="Reference a task file"
                      aria-label="Reference a task file"
                      disabled={busy || locked}
                      onClick={referenceFile}
                    >
                      <IconPaperclip />
                    </button>
                    <ModelPicker
                      providers={data.providers}
                      setup={() => open("Agent setup")}
                      key={id}
                      task={task}
                      disabled={busy || locked || active(task)}
                      refresh={refresh}
                      permissions={() => showPermissions(true)}
                    />
                    <Permissions
                      harness={harness}
                      task={task}
                      mode={policy?.mode}
                      disabled={
                        busy ||
                        active(task) ||
                        locked ||
                        task.status === "Preparing" ||
                        task.status === "Stopping"
                      }
                      open={permissionsOpen}
                      onOpenChange={showPermissions}
                      onChange={(mode) => {
                        if (mode === "dangerous") open("Allow full access?");
                        else
                          perform(() =>
                            invoke("task_mode", {
                              id,
                              mode: mode || null,
                              confirmDanger: false,
                            }),
                          );
                      }}
                    />
                    <span className="grow" />
                    {voice.button}
                    {steerKey && (
                      <button
                        className="btn primary steerAction"
                        disabled={busy || voice.recording || !draft.trim()}
                        onClick={send}
                      >
                        Steer
                      </button>
                    )}
                    {active(task) ? (
                      <button
                        className="roundAction stop"
                        aria-label="Stop"
                        title="Stop"
                        key="stop"
                        onClick={() => perform(() => invoke("stop", { id }))}
                      >
                        <IconSquare fill="currentColor" />
                      </button>
                    ) : (
                      <button
                        className="primary roundAction send"
                        key="send"
                        aria-label="Review before sending"
                        disabled={
                          !canSend || busy || voice.recording || !draft.trim()
                        }
                        onClick={send}
                      >
                        <IconArrowUp />
                      </button>
                    )}
                  </div>
                </div>
                <div className="foot">
                  <WorkflowPicker
                    guide={() => prepare("Project guide")}
                    busy={busy || unavailable}
                    mode={engineering}
                    choose={(m) => {
                      chooseMode(m);
                      localStorage.setItem("engineering:" + id, m);
                    }}
                  />
                  <button
                    className="terminalButton"
                    title={
                      "Open in Terminal · " +
                      (gitTask
                        ? task.branch + " · " + task.base.slice(0, 8)
                        : task.repo)
                    }
                    aria-label="Open in Terminal"
                    disabled={busy || unavailable}
                    onClick={() =>
                      perform(() => invoke("inspect", { id, terminal: true }))
                    }
                  >
                    {gitTask ? <IconGitBranch /> : <IconFolder />}
                    <span className="clip">
                      {gitTask ? (
                        <>
                          cadence/{id.slice(0, 8)}
                          <span className="baseCommit">
                            {" "}
                            · {task.base.slice(0, 8)}
                          </span>
                        </>
                      ) : (
                        folder(task.repo)
                      )}
                    </span>
                  </button>
                  {focusMode ? (
                    <button
                      className="line small push"
                      onClick={() => open("Task usage")}
                    >
                      <IconGauge />
                      {info.percent === null
                        ? fmt(task.tokens)
                        : info.percent + "%"}{" "}
                      tokens
                    </button>
                  ) : (
                    <span className="line push workspaceState">
                      {gitTask && <IconLock />}
                      {unavailable
                        ? "Workspace unavailable"
                        : task.local
                          ? "Local folder"
                          : task.cleaned
                            ? "Branch retained"
                            : "Isolated worktree"}
                    </span>
                  )}
                </div>
              </div>
            </div>
          </>
        )}
      </div>
      {task && !info?.warn && !warning && !modal && (
        <ContextWarning
          id={id}
          meter={data.meters?.[id]}
          perform={perform}
          open={open}
        />
      )}
      {(info?.warn || warning) && (
        <div id="notice" className="alert" role="status">
          <div className="line amber">
            <b>
              {warning
                ? warning.used === 100
                  ? providerName(warning.provider) + " limit reached"
                  : "Low " + providerName(warning.provider) + " allowance"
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
          {gitProject && inWorkspace && (
            <WorkspaceInbox
              key={project + modal}
              section={modal}
              inbox={inbox}
              busy={busy}
              perform={perform}
              start={(entry) => newChat(entry.repo, entry)}
            />
          )}
          {gitProject && modal === "Git & GitHub" && (
            <Repository
              repo={project}
              task={task?.local ? undefined : task}
              initial={gitTab}
              busy={busy}
              perform={perform}
            />
          )}
          {modal === "Project settings" && settings && (
            <ProjectSettings
              repo={project}
              busy={busy}
              initial={settings}
              local={!gitProject}
              save={(settings, approveSetup) =>
                perform(async () => {
                  await invoke("save_policy", {
                    repo: project,
                    settings,
                    approveSetup,
                  });
                  close();
                })
              }
            />
          )}
          {modal === "Allow full access?" && task && (
            <form
              key={id}
              onSubmit={(e) => {
                e.preventDefault();
                if (!new FormData(e.currentTarget).has("confirmDanger")) return;
                perform(async () => {
                  await invoke("task_mode", {
                    id,
                    mode: "dangerous",
                    confirmDanger: true,
                  });
                  close();
                });
              }}
            >
              <p>
                Starting next turn, {provider} can run commands, use the network
                and change files outside this workspace without asking. This
                applies to <strong>{task.title}</strong> until you change its
                permissions.
              </p>
              <label className="choice">
                <input type="checkbox" name="confirmDanger" required />I
                understand the risks of skipping permissions.
              </label>
              <div className="line">
                <button
                  className="btn"
                  type="button"
                  disabled={busy}
                  onClick={close}
                >
                  Cancel
                </button>
                <button
                  className="btn red push"
                  disabled={busy || active(task) || locked}
                >
                  Allow full access
                </button>
              </div>
            </form>
          )}
          {modal === "Retry setup?" && setup && (
            <>
              <p>
                Run this command again in the existing worktree without starting
                an agent?
              </p>
              <pre className="command">{setup}</pre>
              <button
                className="btn primary"
                disabled={busy}
                onClick={() =>
                  perform(async () => {
                    await invoke("run_task", {
                      id,
                      prompt: "Retry setup",
                      action: actionId(),
                      setupOnly: true,
                    });
                    close();
                  })
                }
              >
                Run setup only
              </button>
            </>
          )}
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
                Each builder or reviewer uses one slot, including while waiting
                for approval. Tasks start in order when both the project and
                global limits allow.
              </p>
              <p>
                {data.slots.used} of {data.concurrency} slots in use
                {data.slots.detached + data.slots.uncertain > 0 && (
                  <>
                    {" "}
                    · {data.slots.detached} detached · {data.slots.uncertain}{" "}
                    awaiting verification. Cadence checks for process exit every
                    30 seconds.
                  </>
                )}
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
                  disabled={limitsLocked}
                  defaultValue={data.concurrency}
                />
              </label>
              {limitsLocked && (
                <p>Change this limit when all tasks are idle.</p>
              )}
              <button disabled={busy || limitsLocked} className="btn primary">
                Save limit
              </button>
            </form>
          )}
          {modal === "Project guide" && (
            <GuideEditor
              local={task.local}
              busy={busy}
              context={context}
              save={(guide) =>
                perform(async () => {
                  await invoke("project_guide", { id, guide });
                  setEvidence(await invoke<Evidence>("task_evidence", { id }));
                  close();
                })
              }
            />
          )}
          {modal === "Run checks" && patch && (
            <Checks
              guide={context.guide}
              receipt={evidence.last}
              patchKey={patch.key}
              busy={busy}
              submit={(script) =>
                perform(async () => {
                  await invoke("run_task", {
                    id,
                    action: actionId(),
                    prompt: "Local checks",
                    operation: {
                      kind: "check",
                      script,
                      key: patch.key,
                      approved: true,
                    },
                  });
                  setPages([]);
                  setPatch(null);
                  close();
                })
              }
            />
          )}
          {modal === "Apply locally?" && patch && (
            <>
              <p>
                Create one local commit on <b>{patch.target}</b> at{" "}
                {patch.tip.slice(0, 8)} in {task.repo}? This updates the
                original checkout. Nothing is pushed.
              </p>
              <p>Commit message · {task.title}</p>
              <p>
                Local checks ·{" "}
                {evidence.last?.key === patch.key
                  ? evidence.last.status
                  : "No current result"}
              </p>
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
                    reviewer: { provider: receiver, key: patch.key },
                  });
                  setPages([]);
                  setPatch(null);
                  close();
                });
              }}
            >
              <label>
                Reviewer
                <Dropdown
                  label="Reviewer"
                  value={receiver}
                  onChange={setReviewer}
                  options={[
                    {
                      value: task.provider,
                      label: provider + " · Fresh session",
                    },
                    ...(policy?.cross_review
                      ? data.providers
                          .filter(
                            (h) =>
                              h.id !== task.provider &&
                              h.modes.includes("read-only"),
                          )
                          .map((h) => ({
                            value: h.id,
                            label: h.name + " · Different provider",
                          }))
                      : []),
                  ]}
                />
              </label>
              {!policy?.cross_review && (
                <button
                  className="accent"
                  type="button"
                  onClick={projectSettings}
                >
                  Manage cross-provider review
                </button>
              )}
              <p>
                Send the displayed patch, including new files, and this goal to
                a fresh read-only {providerName(receiver)} session? This uses
                your task budget and may incur{" "}
                {receiver !== task.provider ? "separate " : ""}charges.
              </p>
              {receiver === task.provider && modelSummary}
              {recipient && !recipient.summaries && (
                <p className="small">{recipient.notice}</p>
              )}
              {!receiverReady && (
                <p className="amber">
                  {recipient?.error ?? "Reviewer unavailable."}
                </p>
              )}
              <label>
                Review goal
                <textarea
                  name="goal"
                  className="reviewGoal"
                  required
                  defaultValue={evidence.goal || task.title}
                />
              </label>
              {receiverNeedsTrust ? (
                <button type="button" className="btn" onClick={projectSettings}>
                  Review Claude access
                </button>
              ) : (
                <button
                  className="btn primary"
                  disabled={
                    busy ||
                    !receiverReady ||
                    info.atCap ||
                    locked ||
                    active(task) ||
                    data.meters?.[id]?.at_cap
                  }
                >
                  Send patch for review
                </button>
              )}
            </form>
          )}
          {(modal === "Projects" ||
            modal === "New chat in" ||
            modal === "Add project") && (
            <Projects
              adding={modal === "Add project"}
              projects={data.projects}
              current={project}
              busy={busy}
              choose={(path) =>
                modal === "New chat in" ? newChat(path) : change(path)
              }
              add={add}
              toggle={() => {
                fail("");
                open(modal === "Projects" ? "Add project" : "Projects");
              }}
            />
          )}
          {modal === "Projects in sidebar" && (
            <SidebarProjects
              projects={data.projects}
              view={view}
              save={(projects) => {
                updateView({ ...view, projects });
                close();
              }}
            />
          )}
          {modal === "Move to group" && (
            <MoveToGroup
              chat={grouping}
              view={view}
              save={(next) => {
                updateView(next);
                close();
              }}
            />
          )}
          {modal === "Edit group" && (
            <EditGroup
              group={grouping}
              view={view}
              save={(next) => {
                updateView(next);
                close();
              }}
            />
          )}
          {modal === "CLI sessions" && (
            <>
              <p>
                Show local Codex and Claude Code sessions alongside your tasks.
                Cadence reads the Codex index and parts of Claude logs for
                titles, folders, branches and dates. Titles may contain private
                prompts.
              </p>
              <p>
                Discovery runs locally on launch, focus and refresh. Resuming
                saves a task and a session link. Only a confirmed message starts
                a provider turn.
              </p>
              {sidebar.warnings.map((w) => (
                <p role="alert" className="amber" key={w}>
                  {w}
                </p>
              ))}
              {sidebar.enabled && (
                <p>
                  {sidebar.sessions.length} available sessions. Turning off
                  discovery hides CLI history and keeps tasks you already
                  resumed.
                </p>
              )}
              <div className="line">
                {sidebar.enabled && (
                  <button
                    className="btn"
                    disabled={busy}
                    onClick={() => perform(() => scan())}
                  >
                    <IconRefresh /> Refresh
                  </button>
                )}
                <button
                  className={sidebar.enabled ? "btn" : "btn primary"}
                  disabled={busy}
                  onClick={() =>
                    perform(async () => {
                      await scan(!sidebar.enabled);
                      setScope("all");
                      close();
                    })
                  }
                >
                  {sidebar.enabled ? "Turn off discovery" : "Show CLI sessions"}
                </button>
              </div>
            </>
          )}
          {modal === "Resume CLI session?" && external && (
            <>
              <p className="sessionInfo">
                <b>{external.title}</b>
                <br />
                {providerName(external.provider)} ·{" "}
                {new Date(external.updated * 1000).toLocaleString()}
                <br />
                <code>{external.cwd}</code>
                {!external.local && external.branch && (
                  <>
                    <br />
                    <code>{external.branch}</code>
                  </>
                )}
              </p>
              {!external.stamp ? (
                <p className="amber">
                  The original project folder is missing or unavailable. Restore
                  it and refresh CLI sessions.
                </p>
              ) : (
                <>
                  <p className="sessionInfo">
                    Only continue if you trust <code>{external.repo}</code>.{" "}
                    {external.local
                      ? "This task works directly in the original folder."
                      : "Cadence creates a worktree from the current commit. Uncommitted files stay behind."}
                  </p>
                  <p>
                    The first message you confirm will continue a copy of the
                    session with {providerName(external.provider)}. The original
                    stays intact. Earlier messages remain in the CLI.
                  </p>
                  <button
                    className="btn primary"
                    disabled={busy}
                    onClick={() => resume(external)}
                  >
                    Resume in Cadence
                  </button>
                </>
              )}
            </>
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
                {[...data.tasks, ...sidebar.sessions]
                  .filter(
                    (t) =>
                      ("status" in t && matches.includes(t.id)) ||
                      [
                        t.title,
                        t.repo,
                        t.branch,
                        t.provider,
                        "cwd" in t ? t.cwd : "",
                      ]
                        .join(" ")
                        .toLowerCase()
                        .includes(search.toLowerCase()),
                  )
                  .map((row) => (
                    <SessionRow
                      row={row}
                      key={entryKey(row)}
                      selected={id}
                      busy={busy}
                      choose={choose}
                    />
                  ))}
              </div>
            </>
          )}
          {modal === "Chat summary" && task && <ChatSummary task={task} />}
          {modal === "Rename chat" && task && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const title = String(
                  new FormData(e.currentTarget).get("title") ?? "",
                ).trim();
                if (!title) return;
                perform(async () => {
                  await invoke("rename_task", { id, title });
                  close();
                });
              }}
            >
              <label>
                Chat name
                <input
                  className="form-control"
                  name="title"
                  maxLength={120}
                  defaultValue={task.title}
                  required
                />
              </label>
              <p className="small">
                New chats are named from their first message.
              </p>
              <button className="btn primary" disabled={busy}>
                Save name
              </button>
            </form>
          )}
          {modal === "Task usage" && task && (
            <>
              <p>{task.title}</p>
              <Timings timing={evidence.timing} />
              {!harness?.metered && (
                <p className="amber">
                  {provider} does not report usage. Runs are blocked while this
                  task has a token or spending limit.
                </p>
              )}
              <Meter task={task} />
              <p>
                {fmt(task.tokens)} tokens reported
                {task.budget ? " of " + fmt(task.budget) : " · No task limit"}.
                Account quotas and context windows are separate.
              </p>
              <Metering
                key={id}
                task={task}
                meter={data.meters?.[id]}
                busy={busy}
                perform={perform}
              />
              <b>Account usage</b>
              {quotas.length ? (
                quotas.map((q) => (
                  <p key={q.id}>
                    {providerName(q.provider)} · {quotaWindow(q)} window ·{" "}
                    {100 - q.used}% left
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
          {modal === "Task messages" && task && (
            <TaskMessages
              task={task}
              data={data}
              perform={perform}
              busy={busy}
              close={close}
              actionId={actionId}
            />
          )}
          {modal === "Steer " + provider + "?" && task && (
            <>
              <p>
                Send this update to {provider} in the active task.{" "}
                {harness?.needsGrant &&
                  "Claude may use a follow-up turn if the current one finishes first. "}
                Additional usage may incur charges.
              </p>
              <pre className="command">{pending}</pre>
              <p className={task.mode === "dangerous" ? "red" : ""}>
                {modeDetails(task.mode, harness)}
              </p>
              {steerKey !== expectedTurn && (
                <p className="amber">
                  This turn is no longer available. Your draft is saved.
                </p>
              )}
              <button
                className="btn primary"
                disabled={busy || steerKey !== expectedTurn}
                onClick={() =>
                  perform(async () => {
                    await invoke("send_update", {
                      address: address(task, task),
                      key: expectedTurn,
                      body: pending,
                      action: actionId(),
                    });
                    if (
                      drafts.current.get(id) === pending ||
                      !drafts.current.has(id)
                    ) {
                      drafts.current.delete(id);
                      setDraft("");
                    }
                    setPages([]);
                    close();
                  })
                }
              >
                Steer {provider}
              </button>
            </>
          )}
          {modal === "Run with " + provider + "?" && (
            <>
              <p>
                Send this prompt and relevant project context to {provider} for{" "}
                {folder(task.repo)}? Your signed-in account may incur charges.
              </p>
              {modelSummary}
              {harness && !harness.summaries && (
                <p className="small">{harness.notice}</p>
              )}
              {data.links?.some(([from]) => from === id) && (
                <p className="amber">
                  Final reply sharing is on for this task. Manage destinations
                  in Task messages.
                </p>
              )}
              {repair ? (
                <div className="engineering">
                  <p>
                    One repair for this failed check. Review the diagnostic
                    before sharing it. Approve a new check after the patch
                    changes.
                  </p>
                  <label>
                    Prompt to send
                    <textarea
                      ref={promptRef}
                      rows={10}
                      defaultValue={pending}
                    />
                  </label>
                </div>
              ) : (
                <BriefEditor
                  mode={sendingMode}
                  helpers={!!harness?.helpers && allowAgents}
                  goal={pending}
                  context={context}
                  readOnly={task.mode === "read-only"}
                  form={promptRef}
                />
              )}
              {!repair && harness?.helpers && (
                <label className="small allowHelpers">
                  <input
                    type="checkbox"
                    checked={allowAgents}
                    onChange={(e) => setAllowAgents(e.target.checked)}
                  />{" "}
                  Allow {provider} subagents for this turn
                </label>
              )}
              {!repair && harness?.helpers && allowAgents && (
                <>
                  <form
                    className="line helperLimits"
                    ref={helperFields}
                    onSubmit={(e) => e.preventDefault()}
                  >
                    <label className="small grow">
                      Max helpers
                      <input
                        className="form-control"
                        type="number"
                        min={1}
                        max={8}
                        name="helpers"
                        defaultValue={2}
                        required
                      />
                    </label>
                    <label className="small grow">
                      Turn token limit
                      <input
                        className="form-control"
                        type="number"
                        min={1}
                        max={10000000}
                        name="tokens"
                        defaultValue={100000}
                        required
                      />
                    </label>
                  </form>
                  <p className="small">
                    Helpers share this workspace and slot. The token budget
                    includes the lead. Cadence stops on reported limits, so
                    usage can overshoot.
                    {data.meters?.[id]?.limit_cents
                      ? " Task spending limit $" +
                        (data.meters[id].limit_cents! / 100).toFixed(2) +
                        "."
                      : " Set a dollar limit in Task usage."}
                  </p>
                </>
              )}
              <p className={task.mode === "dangerous" ? "red" : ""}>
                {modeDetails(task.mode, harness)}{" "}
                {task.local
                  ? task.mode === "read-only"
                    ? "This task reads the original folder."
                    : "Edits go directly into the original folder."
                  : "Worktrees do not isolate all local data."}
              </p>
              {setup && (
                <>
                  <p>Approved setup runs first in this worktree.</p>
                  <pre className="command">{setup}</pre>
                </>
              )}
              {receiverNeedsTrust ? (
                <button className="btn" onClick={projectSettings}>
                  Review Claude access
                </button>
              ) : (
                <button
                  className="btn primary"
                  disabled={busy || !canSend}
                  onClick={run}
                >
                  Send to {provider}
                </button>
              )}
            </>
          )}
          {modal === "Force stop detached run?" && task && (
            <>
              <p>
                This will immediately end the disconnected process group for{" "}
                <strong>{task.title}</strong>. Partial changes may remain in the
                workspace.
              </p>
              <p>
                Cadence checks ownership again and keeps the task locked until
                every process in the group exits.
              </p>
              <div className="actions">
                <button className="btn" onClick={close} disabled={busy}>
                  Cancel
                </button>
                <button
                  className="btn red"
                  disabled={busy || task.detached_run !== stopRun}
                  onClick={() =>
                    perform(async () => {
                      await invoke("force_stop", { id, run: stopRun });
                      close();
                    })
                  }
                >
                  Force stop run
                </button>
              </div>
            </>
          )}
          {modal === "Clear conversation?" && task && (
            <>
              <p>
                Remove local messages and the draft for <b>{task.title}</b>,
                then start with a fresh session. Task links are removed. Copies
                in other conversations, project files, usage and provider
                history remain.
              </p>
              <button
                className="btn red"
                disabled={busy || active(task)}
                onClick={() =>
                  perform(async () => {
                    await invoke("erase", { id });
                    setPatch(null);
                    drafts.current.delete(id);
                    setDraft("");
                    setMessages([]);
                    setPages([]);
                    close();
                  })
                }
              >
                Clear local history
              </button>
            </>
          )}
          {modal === "Code progress" && task && (
            <CodeProgress key={id} task={task} />
          )}
          {modal === "Agent setup" && (
            <AgentSetup
              data={data}
              busy={busy}
              perform={perform}
              close={close}
            />
          )}
          {modal === "Agent updates" && (
            <AgentUpdates data={data} busy={busy} perform={perform} />
          )}
          {modal === "Provider and privacy" && (
            <>
              <Privacy />
              {data.providers.map((h) => (
                <p key={h.id}>
                  {h.error || h.name + " " + h.version + " · " + h.notice}
                </p>
              ))}
              <button
                className="btn"
                disabled={busy || data.checking}
                onClick={() => perform(() => invoke("verify_providers"))}
              >
                <IconRefresh />
                {data.checking ? "Checking providers…" : "Recheck providers"}
              </button>
              <button
                className="btn"
                disabled={busy}
                onClick={() => open("Agent updates")}
              >
                <IconDownload /> Agent updates
              </button>
              <p>
                Cadence checks installed CLIs at startup. Updates require a
                verified release or a pinned package.
              </p>
              <p>
                Cadence stores history in local SQLite and sends no analytics.
                Your selected provider receives your requests and project
                context. Privacy controls vary by provider. Other provider
                traffic can still occur.
              </p>
              <p>
                Claude offers file tools. Codex restricts network access for
                sandboxed commands. · {data.concurrency} concurrent agent slots
              </p>
              <p>
                Close the window during a run to keep working in the menu bar.
              </p>
              {task && (
                <button
                  className="btn red"
                  disabled={busy || active(task)}
                  onClick={() => open("Clear conversation?")}
                >
                  <IconTrash />
                  Clear local conversation
                </button>
              )}
            </>
          )}
          {errorBox}
        </Modal>
      )}
    </>
  );
}
createRoot(document.getElementById("app")!).render(<App />);
