import { Dropdown } from "./Dropdown";
import { IconShieldCheck } from "@tabler/icons-react";
import { useState } from "react";
import type { Harness, Policy, Task } from "./model";

export function modeName(value?: string) {
  switch (value) {
    case "read-only":
      return "Read-only";
    case "auto":
      return "Auto";
    case "dangerous":
      return "Full access";
    default:
      return "Supervised";
  }
}

export function modeDetails(mode: string, harness?: Harness) {
  if (!harness?.modes.includes(mode)) return "Choose a supported mode.";
  switch (mode) {
    case "dangerous":
      return "Dangerously skip permissions. Shell commands and edits can run without approval, access the network and change files outside this workspace.";
    case "auto":
      return !harness.modes.includes("dangerous") || harness.fileApprovals
        ? harness.name +
            " can edit files in this workspace without asking. Shell commands are disabled."
        : "Codex can edit files and run sandboxed commands. Requests for more access are denied.";
    case "read-only":
      return "Read-only. Agent edits are blocked.";
    default:
      return harness.fileApprovals
        ? harness.name +
            " asks before each file edit. Shell commands are disabled."
        : "Codex can edit workspace files and asks before running commands that need more access.";
  }
}

const defaults = ["supervised", "read-only"].map((value) => ({
  value,
  label: modeName(value),
}));

export function Permissions({
  harness,
  mode,
  task,
  disabled,
  open,
  onOpenChange,
  onChange,
}: {
  harness?: Harness;
  mode?: string;
  task: Task;
  disabled: boolean;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onChange: (value: string) => void;
}) {
  const inherited = !task.mode_override;
  return (
    <Dropdown
      label="Chat permissions"
      title={`Chat permissions · ${inherited ? "Project default · " : ""}${modeName(task.mode)}. ${modeDetails(task.mode, harness)}`}
      className={
        "footMode " +
        (task.mode === "dangerous"
          ? "red"
          : task.mode === "auto"
            ? "accent"
            : "")
      }
      icon={<IconShieldCheck />}
      disabled={disabled}
      open={open && !disabled}
      onOpenChange={onOpenChange}
      display={modeName(task.mode)}
      value={task.mode_override ?? ""}
      onChange={onChange}
      options={[
        {
          value: "",
          label: "Use project default",
          detail: `Follow project settings (currently ${modeName(mode)}).`,
        },
        {
          value: "read-only",
          label: "Read-only",
          detail: "Inspect files without editing them.",
        },
        {
          value: "supervised",
          label: "Supervised",
          detail: modeDetails("supervised", harness),
        },
        { value: "auto", label: "Auto", detail: modeDetails("auto", harness) },
        {
          value: "dangerous",
          label: "Full access",
          detail:
            "Dangerously skip permissions. Commands can affect files outside this workspace.",
          danger: true,
        },
      ].filter((option) =>
        harness?.modes.includes(option.value || mode || "supervised"),
      )}
    />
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
        <Dropdown
          label="Default permissions"
          name="mode"
          defaultValue={initial.mode}
          options={defaults}
        />
      </label>
      <p>
        Choose Auto or Full access for an individual chat using the shield
        beside the model.
      </p>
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
            <Dropdown
              label="Parallel agents in this project"
              name="concurrency"
              defaultValue={String(initial.concurrency ?? "")}
              options={[
                { value: "", label: "Use global limit" },
                ...Array.from({ length: 10 }, (_, i) => ({
                  value: String(i + 1),
                  label: String(i + 1),
                })),
              ]}
            />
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
