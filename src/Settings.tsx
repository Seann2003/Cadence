import { useState } from "react";
import type { Policy, Task } from "./model";

export function modeName(value?: string) {
  switch (value) {
    case "read-only":
      return "Read-only";
    case "auto":
      return "Auto";
    case "dangerous":
      return "Dangerous";
    default:
      return "Supervised";
  }
}

export function modeDetails(mode: string, claude: boolean) {
  switch (mode) {
    case "dangerous":
      return "Dangerously skip permissions. Shell commands and edits can run without approval, access the network and change files outside this workspace.";
    case "auto":
      return claude
        ? "Auto allows validated edits inside the task folder. Shell commands are disabled."
        : "Auto allows workspace writes and sandboxed commands. Escalations are denied.";
    case "read-only":
      return "Read-only. Agent edits are blocked.";
    default:
      return claude
        ? "Claude can read files and request individual edits. Shell commands are disabled."
        : "Codex can edit files. Escalated commands require permission.";
  }
}

export function Permissions({ mode, task }: { mode?: string; task?: Task }) {
  const [selected, select] = useState(task?.mode_override ?? "");
  return (
    <>
      <label>
        Task permissions
        <select
          name="mode"
          value={selected}
          onChange={(e) => select(e.target.value)}
        >
          <option value="">Project default · {modeName(mode)}</option>
          <option value="read-only">Read-only</option>
          <option value="supervised">Supervised</option>
          <option value="auto">Auto</option>
          {task && (
            <option value="dangerous">Dangerously skip permissions</option>
          )}
        </select>
      </label>
      {task && (
        <p className={selected === "dangerous" ? "red" : ""}>
          {modeDetails(
            selected || mode || "supervised",
            task.provider === "claude",
          )}
        </p>
      )}
      {selected === "dangerous" && (
        <label className="choice">
          <input type="checkbox" name="confirmDanger" required /> I accept
          unrestricted command access for this task.
        </label>
      )}
    </>
  );
}

export function ProjectSettings({
  repo,
  initial,
  local,
  busy,
  save,
}: {
  repo: string;
  initial: Policy;
  local: boolean;
  busy: boolean;
  save: (next: Policy, approved: boolean) => void;
}) {
  const [setup, edit] = useState(initial.setup);
  const [approved, approve] = useState(false);
  const changed = setup.length > 0 && setup !== initial.setup;
  return (
    <form
      className="settings"
      onSubmit={(e) => {
        e.preventDefault();
        const form = new FormData(e.currentTarget);
        save(
          {
            ...initial,
            mode: String(form.get("mode")),
            setup,
            claude_trusted: form.has("claude"),
            cross_review: form.has("crossReview"),
            concurrency: Number(form.get("concurrency")) || null,
          },
          approved,
        );
      }}
    >
      <p className="projectPath">{repo}</p>
      <label>
        Default permissions
        <select name="mode" defaultValue={initial.mode}>
          <option value="supervised">Supervised</option>
          <option value="read-only">Read-only</option>
        </select>
      </label>
      <label className="choice">
        <input
          type="checkbox"
          name="claude"
          defaultChecked={initial.claude_trusted}
        />
        Trust Claude Code with this project
      </label>
      <p>
        Claude can receive code from{" "}
        {local
          ? "this local folder"
          : "this repository and its Cadence worktrees across revisions"}
        . Uncheck to block future launches and resumes. Stop active runs
        separately.
      </p>
      {!local && (
        <>
          <label className="choice">
            <input
              type="checkbox"
              name="crossReview"
              defaultChecked={initial.cross_review}
            />
            Allow cross-provider review
          </label>
          <p>
            Each review asks before sharing the patch and goal with the other
            provider. Separate charges may apply. Claude also requires project
            trust.
          </p>
          <label>
            Parallel agents in this project
            <select name="concurrency" defaultValue={initial.concurrency ?? ""}>
              <option value="">Use global limit</option>
              {Array.from({ length: 10 }, (_, i) => (
                <option key={i + 1} value={i + 1}>
                  {i + 1}
                </option>
              ))}
            </select>
          </label>
          <p>
            The global limit still applies. Change this when the project is
            idle.
          </p>
        </>
      )}
      {!local && (
        <label>
          Worktree setup · optional
          <input
            className="form-control"
            autoComplete="off"
            spellCheck={false}
            value={setup}
            placeholder="npm ci"
            maxLength={4096}
            onChange={(e) => {
              edit(e.target.value);
              approve(false);
            }}
          />
        </label>
      )}
      {!local && setup && (
        <>
          <p>
            Runs with /bin/sh at the root of each new or restored task worktree
            before the first builder turn, even in read-only mode. Uses
            temporary HOME and TMPDIR, a system and Homebrew PATH, and no copied
            environment files.
          </p>
          <p>
            Scripts can change between revisions and access local files and the
            network. Only approve trusted commands. Keep secrets out of this
            field.
          </p>
          {changed && (
            <label className="choice">
              <input
                type="checkbox"
                checked={approved}
                onChange={(e) => approve(e.target.checked)}
              />
              Approve this exact command
            </label>
          )}
        </>
      )}
      <button className="btn primary" disabled={busy || (changed && !approved)}>
        Save project settings
      </button>
    </form>
  );
}
