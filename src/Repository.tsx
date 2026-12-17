import { Dropdown } from "./Dropdown";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  IconBrandGithub,
  IconGitBranch,
  IconCloudUpload,
  IconFileDiff,
  IconChevronDown,
  IconRefresh,
  IconGitPullRequest,
  IconCircleDot,
  IconPlayerPlay,
} from "@tabler/icons-react";
import { active, folder, type Task } from "./model";
import { Diff } from "./Diff";
import type { Entry } from "./Inbox";
import { GitHub } from "./GitHub";
import "./repository.css";

const tabs = [
  "Changes",
  "Branches",
  "Pull requests",
  "Issues",
  "Actions",
] as const;
export type Tab = (typeof tabs)[number];
export type Status = {
  branch: string;
  origin: string | null;
  head: string;
  base: string;
  added: number;
  removed: number;
  new_files: number;
  branches: string[];
  remotes: string[];
  ahead: number;
  dirty: boolean;
  pushable: boolean;
  key: string;
  diff: string;
  changes: string;
  commits: string;
  blocked: string | null;
};
type Remote = Pick<Status, "origin" | "branch">;
const isCheckout = (data: Remote): data is Status => "key" in data;
type Context = { repo: string; task?: Task };
type Operation = Record<string, unknown>;
const git = <T,>(repo: string, id: string | undefined, operation: Operation) =>
  invoke<T>("git_panel", { target: { repo, id }, operation });
export type Confirm = (
  title: string,
  detail: string,
  action: () => Promise<string>,
) => void;
function Stats({ info }: { info: Status }) {
  return (
    <span className="line gitStats">
      <span className="green">+{info.added}</span>
      <span className="red">−{info.removed}</span>
    </span>
  );
}

export function GitDock({
  repo,
  task,
  open,
  disabled,
  dialog,
}: Context & { open: (tab: Tab) => void; disabled: boolean; dialog: boolean }) {
  const [info, show] = useState<Status>();
  const [error, fail] = useState("");
  const id = task?.id;
  useEffect(() => {
    if (dialog) return;
    let cancelled = false;
    const update = () =>
      git<Status>(repo, id, { kind: "summary" })
        .then((s) => {
          if (!cancelled) {
            show(s);
            fail("");
          }
        })
        .catch((e) => {
          if (!cancelled) {
            show(undefined);
            fail(String(e));
          }
        });
    update();
    window.addEventListener("focus", update);
    return () => {
      cancelled = true;
      window.removeEventListener("focus", update);
    };
  }, [repo, id, task?.status, task?.cleaned, dialog]);
  return (
    <div className="gitDock">
      <div className="line">
        <button
          className="grow"
          disabled={disabled}
          title={info?.branch ?? error}
          aria-label="Manage branches"
          onClick={() => open("Branches")}
        >
          <IconGitBranch />
          <span className="clip">
            {info?.branch || task?.branch || folder(repo)}
          </span>
          <IconChevronDown className="push" />
        </button>
        <button
          className="ic"
          disabled={disabled}
          title="GitHub"
          aria-label="GitHub"
          onClick={() => open("Pull requests")}
        >
          <IconBrandGithub />
        </button>
      </div>
      <button disabled={disabled} onClick={() => open("Changes")}>
        <IconCloudUpload />
        Commit &amp; push
        <IconChevronDown className="push" />
      </button>
      <button
        disabled={disabled}
        title={
          info
            ? "Compared to the merge base with " +
              info.base +
              " · " +
              info.new_files +
              " untracked files excluded until preview"
            : error
        }
        onClick={() => open("Changes")}
      >
        <IconFileDiff />
        <span className="clip grow">
          Changes {info && <span className="muted">vs {info.base}</span>}
        </span>

        {info &&
          (info.new_files > 0 && !info.added && !info.removed ? (
            <span className="green">{info.new_files} new</span>
          ) : (
            <Stats info={info} />
          ))}
      </button>
    </div>
  );
}

export function Repository({
  repo,
  task,
  initial,
  entry,
  busy,
  perform,
}: Context & {
  initial: Tab;
  entry?: Entry;
  busy: boolean;
  perform: (f: () => Promise<void>) => Promise<void>;
}) {
  const [tab, select] = useState<Tab>(initial);
  const [project, setProject] = useState(!task);
  const [current, show] = useState<{ scope: string; data: Status | Remote }>();
  const [error, fail] = useState("");
  const [notice, notify] = useState("");
  const [version, refresh] = useState(0);
  const [confirmation, ask] = useState<{
    title: string;
    detail: string;
    action: () => Promise<string>;
  }>();
  const local = tab === "Changes" || tab === "Branches";
  const id = project ? undefined : task?.id;
  const scope = local ? JSON.stringify([repo, id, version]) : repo;
  const info = entry
    ? { origin: entry.origin, branch: "" }
    : current?.scope === scope
      ? current.data
      : undefined;
  useEffect(() => {
    if (entry) return;
    let cancelled = false;
    fail("");
    git<Status | Remote>(repo, local ? id : undefined, {
      kind: local ? "preview" : "remote",
    })
      .then((v) => {
        if (!cancelled) show({ scope, data: v });
      })
      .catch((e) => {
        if (!cancelled) {
          show(undefined);
          fail(String(e));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [scope, version]);
  const confirm: Confirm = (title, detail, action) => {
    notify("");
    ask({ title, detail, action });
  };
  const run = async () => {
    if (!confirmation) return;
    await perform(async () => {
      ask(undefined);
      notify(await confirmation.action());
      entry?.changed();
      refresh((v) => v + 1);
    });
  };
  const write = (operation: Operation) =>
    git<{ notice: string }>(repo, id, operation).then((r) => r.notice);
  const icons = [
    IconFileDiff,
    IconGitBranch,
    IconGitPullRequest,
    IconCircleDot,
    IconPlayerPlay,
  ];
  return (
    <div className="repository">
      <div className="line repoTabs">
        {entry ? (
          <>
            <button
              className="btn"
              disabled={busy || !!confirmation}
              onClick={entry.back}
            >
              ← All {tab.toLowerCase()}
            </button>
            <span className="clip" title={repo}>
              {entry.origin} #{entry.number}
            </span>
            <button
              className="btn primary push"
              disabled={busy || !!confirmation}
              onClick={entry.start}
            >
              New agent task
            </button>
          </>
        ) : (
          tabs.map((name, i) => {
            const Icon = icons[i];
            return (
              <button
                key={name}
                disabled={!!confirmation || busy}
                aria-pressed={tab === name}
                onClick={() => {
                  select(name);
                  notify("");
                }}
              >
                <Icon />
                {name}
              </button>
            );
          })
        )}
        <button
          className="ic push"
          title="Refresh repository"
          aria-label="Refresh repository"
          disabled={busy || !!confirmation}
          onClick={() => {
            refresh((v) => v + 1);
            notify("");
          }}
        >
          <IconRefresh />
        </button>
      </div>
      {!entry && (
        <div className="line repoTitle">
          <span className="clip" title={repo}>
            {info?.origin || folder(repo)}
          </span>
          {local && task && (
            <Dropdown
              className="push"
              label="Git checkout"
              value={project ? "project" : "task"}
              disabled={busy || !!confirmation}
              onChange={(value) => {
                setProject(value === "project");
                notify("");
              }}
              options={[
                { value: "task", label: "Task worktree" },
                { value: "project", label: "Project checkout" },
              ]}
            />
          )}
        </div>
      )}
      {notice && (
        <p className="green" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p className="amber" role="alert">
          {error}
        </p>
      )}
      {confirmation && (
        <div className="gitConfirm">
          <b>{confirmation.title}</b>
          <pre>{confirmation.detail}</pre>
          <div className="line">
            <button
              className="btn"
              disabled={busy}
              onClick={() => ask(undefined)}
            >
              Cancel
            </button>
            <button className="btn primary" disabled={busy} onClick={run}>
              {busy ? "Working…" : "Confirm " + confirmation.title}
            </button>
          </div>
        </div>
      )}
      <div hidden={!!confirmation} className="repoBody" inert={busy}>
        {!error && !info && <p role="status">Reading repository…</p>}
        {info &&
          (isCheckout(info) ? (
            <Checkout
              key={scope}
              info={info}
              tab={tab}
              task={project ? undefined : task}
              write={write}
              confirm={confirm}
              busy={busy}
            />
          ) : info.origin ? (
            <GitHub
              key={tab + info.origin}
              entry={entry}
              repo={repo}
              origin={info.origin}
              tab={tab}
              version={version}
              branch={task?.branch || info.branch}
              confirm={confirm}
              busy={busy}
            />
          ) : (
            <p>
              Set a github.com HTTPS or SSH origin for this project to use
              GitHub.
            </p>
          ))}
      </div>
    </div>
  );
}

function Checkout({
  info,
  tab,
  task,
  write,
  confirm,
  busy,
}: {
  info: Status;
  tab: Tab;
  task?: Task;
  write: (op: Operation) => Promise<string>;
  confirm: Confirm;
  busy: boolean;
}) {
  const [message, edit] = useState("");
  const [name, rename] = useState("");
  const [compare, toggle] = useState(!info.dirty);
  const disabled = busy || !!(task && active(task));
  const { key, branch, origin, blocked } = info;
  const switchTo = (branch: string, create: boolean, track = false) =>
    confirm(
      track
        ? "track remote branch"
        : create
          ? "create branch"
          : "switch branch",
      info.branch +
        " → " +
        (track ? "origin/" : "") +
        branch +
        " in the original checkout",
      () => write({ kind: "switch", key, branch, create, track }),
    );
  const publish = (push: boolean) =>
    confirm(
      info.dirty ? (push ? "commit and push" : "commit") : "push",
      [
        task ? "Task worktree" : "Project checkout",
        branch + " · " + info.head.slice(0, 10),
        "Git hooks are disabled for this operation.",
        info.dirty
          ? "Commit all changes, including untracked files.\n" + message.trim()
          : "",
        push
          ? "Push to " +
            origin +
            " · " +
            branch +
            ". Includes existing commits on this branch. Check earlier commits for secrets."
          : "",
      ]
        .filter(Boolean)
        .join("\n"),
      () =>
        write({
          kind: "publish",
          key,
          message: info.dirty ? message : null,
          push,
        }),
    );
  return (
    <>
      <div className="line">
        <IconGitBranch />
        <b className="clip" title={branch}>
          {branch}
        </b>
        <code>{info.head.slice(0, 8)}</code>
        {origin && (
          <button
            className="btn push"
            disabled={disabled}
            onClick={() =>
              confirm("fetch origin", origin, () =>
                write({ kind: "fetch", origin }),
              )
            }
          >
            Fetch origin
          </button>
        )}
      </div>
      {tab === "Branches" ? (
        <>
          {task ? (
            <p>
              Cadence keeps this task on its own branch. Select Project checkout
              above to create or switch local branches.
            </p>
          ) : (
            <>
              <div className="line">
                <input
                  className="grow"
                  placeholder="New branch name"
                  aria-label="New branch name"
                  value={name}
                  onChange={(e) => rename(e.target.value)}
                />
                <button
                  className="btn"
                  disabled={disabled || !name.trim() || info.dirty}
                  onClick={() => switchTo(name.trim(), true)}
                >
                  Create &amp; switch
                </button>
              </div>
              {info.dirty && (
                <p className="amber">
                  Commit your changes before switching branches.
                </p>
              )}
            </>
          )}
          <h3>Local branches</h3>
          {info.branches.map((b) => (
            <div className="line repoRow" key={b}>
              <IconGitBranch />
              <span className="clip" title={b}>
                {b}
              </span>
              {b === branch ? (
                <span className="accent push">Current</span>
              ) : (
                !task &&
                !b.startsWith("cadence/") && (
                  <button
                    className="btn push"
                    disabled={disabled || info.dirty}
                    onClick={() => switchTo(b, false)}
                  >
                    Switch
                  </button>
                )
              )}
            </div>
          ))}
          {info.remotes.length > 0 && <h3>Remote branches · origin</h3>}
          {info.remotes.map((b) => (
            <div className="line repoRow" key={"origin/" + b}>
              <IconGitBranch />
              <span className="clip" title={b}>
                {b}
              </span>
              {!task &&
                !info.branches.includes(b) &&
                !b.startsWith("cadence/") && (
                  <button
                    className="btn push"
                    disabled={disabled || info.dirty}
                    onClick={() => switchTo(b, false, true)}
                  >
                    Track &amp; switch
                  </button>
                )}
            </div>
          ))}
        </>
      ) : (
        <>
          <div className="line wrap">
            <button aria-pressed={!compare} onClick={() => toggle(false)}>
              Uncommitted
            </button>
            <button
              className="clip"
              aria-pressed={compare}
              onClick={() => toggle(true)}
            >
              vs {info.base}
            </button>
            <span className="push" />
            {compare ? (
              <Stats info={info} />
            ) : (
              <small>{info.dirty ? "Working tree" : "Clean"}</small>
            )}
          </div>
          {info.ahead > 0 && (
            <details>
              <summary>
                {info.ahead} {info.ahead === 1 ? "commit" : "commits"} ahead of{" "}
                {info.base}
                {info.ahead > 50 && " · showing latest 50"}
              </summary>
              <pre>{info.commits}</pre>
            </details>
          )}
          <Diff patch={compare ? info.diff : info.changes} />
          {blocked && <p className="amber">{blocked}</p>}
          {info.dirty && (
            <input
              aria-label="Commit message"
              placeholder="Commit message"
              value={message}
              maxLength={4096}
              onChange={(e) => edit(e.target.value)}
            />
          )}
          <div className="line wrap">
            {info.dirty && (
              <button
                className="btn"
                disabled={disabled || !!blocked || !message.trim()}
                onClick={() => publish(false)}
              >
                Commit
              </button>
            )}
            {info.pushable ? (
              <button
                className="btn primary"
                disabled={
                  disabled ||
                  !!blocked ||
                  (info.dirty
                    ? !message.trim()
                    : !info.ahead && info.base === "origin/" + branch)
                }
                onClick={() => publish(true)}
              >
                {info.dirty ? "Commit & push" : "Push branch"}
              </button>
            ) : (
              <span className="small muted">
                Push requires a matching GitHub origin.
              </span>
            )}
            {info.dirty && (
              <small className="muted">
                {info.new_files} new {info.new_files === 1 ? "file" : "files"}{" "}
                included
              </small>
            )}
          </div>
        </>
      )}
    </>
  );
}
