import { Dropdown } from "./Dropdown";
import { useState } from "react";
import {
  IconBook2,
  IconChecks,
  IconAdjustmentsHorizontal,
} from "@tabler/icons-react";
import {
  brief,
  criteria,
  descriptions,
  guidance,
  modes,
  type Engineering,
  type Guide,
  type Evidence,
  type Context,
  type Check,
} from "./engineering";
import "./engineering.css";

export function WorkflowPicker({
  mode,
  choose,
  guide,
  busy,
}: {
  mode: Engineering;
  choose: (m: Engineering) => void;
  guide: () => void;
  busy: boolean;
}) {
  return (
    <>
      <Dropdown
        className="workflowPicker"
        title={descriptions[mode]}
        icon={<IconAdjustmentsHorizontal />}
        label="Engineering mode"
        value={mode}
        onChange={(value) => choose(value as Engineering)}
        options={modes.map((m) => ({
          value: m,
          label: m,
          detail: descriptions[m],
        }))}
      />
      <button
        className="guideButton"
        type="button"
        title="Project guide"
        aria-label="Project guide"
        disabled={busy}
        onClick={guide}
      >
        <IconBook2 />
      </button>
    </>
  );
}

export function GuideEditor({
  context,
  local,
  busy,
  save,
}: {
  context: Context;
  local: boolean;
  busy: boolean;
  save: (g: Guide) => void;
}) {
  return (
    <form
      className="engineering"
      onSubmit={(e) => {
        e.preventDefault();
        const fields = new FormData(e.currentTarget);
        save({
          notes: String(fields.get("notes")),
          recipe: local ? context.guide.recipe : String(fields.get("recipe")),
        });
      }}
    >
      <p>
        Local to this project. Include durable rules, useful paths and
        regressions to avoid. Notes appear in the editable brief before sending.
      </p>
      <label>
        Project notes
        <textarea
          rows={6}
          maxLength={6000}
          name="notes"
          defaultValue={context.guide.notes}
          placeholder={
            "Preserve the existing API shape.\n[apps/web] Check keyboard navigation."
          }
        />
      </label>
      {!local && (
        <>
          <p>
            Prefix a line with [apps/web] to include it only when that package
            or a child package is selected.
          </p>
          {context.packages.length > 0 && (
            <details>
              <summary>{context.packages.length} tracked manifests</summary>
              <pre className="command">{context.packages.join("\n")}</pre>
            </details>
          )}
          <label>
            Local check command
            <textarea
              rows={3}
              name="recipe"
              maxLength={4096}
              defaultValue={context.guide.recipe}
              placeholder={"npm ci --ignore-scripts\nnpm test"}
            />
          </label>
          <p>
            Saved commands require approval each time. Use an isolated Git task
            for local checks. Keep credentials out of both fields.
          </p>
        </>
      )}
      <button className="btn primary" disabled={busy}>
        Save project guide
      </button>
    </form>
  );
}

export function BriefEditor({
  mode,
  goal,
  context,
  readOnly,
  helpers,
  form,
}: {
  mode: Engineering;
  goal: string;
  context: Context;
  readOnly: boolean;
  helpers: boolean;
  form: React.RefObject<HTMLTextAreaElement | null>;
}) {
  const [custom, setCustom] = useState<string>();
  const [manifest, select] = useState("");
  const [constraints, constrain] = useState("");
  const [done, edit] = useState(() => criteria(goal, mode));
  const [include, toggle] = useState(true);
  const notes = include ? guidance(context.guide.notes, manifest) : "";
  const prompt = brief(
    goal,
    mode,
    done,
    notes,
    manifest,
    readOnly,
    constraints,
    helpers,
  );
  return (
    <div className="engineering">
      <p>
        <b>{mode}</b> ·{" "}
        {readOnly && mode !== "Quick" ? "Inspection only" : descriptions[mode]}
      </p>
      {mode !== "Quick" && (
        <details>
          <summary>Edit criteria and project context</summary>
          <fieldset disabled={custom !== undefined}>
            {context.packages.length > 0 && (
              <label>
                Package context
                <Dropdown
                  label="Package context"
                  value={manifest}
                  onChange={select}
                  disabled={custom !== undefined}
                  options={[
                    { value: "", label: "Project-wide" },
                    ...context.packages.map((name) => ({
                      value: name,
                      label: name,
                    })),
                  ]}
                />
              </label>
            )}
            {context.guide.notes && (
              <label className="choice">
                <input
                  type="checkbox"
                  checked={include}
                  onChange={(e) => toggle(e.target.checked)}
                />
                Include matching project notes
              </label>
            )}
            <label>
              Constraints and paths
              <textarea
                placeholder="Optional · preserve current API, focus on src/…"
                rows={2}
                value={constraints}
                onChange={(e) => constrain(e.target.value)}
              />
            </label>
            <label>
              Done when
              <textarea
                rows={4}
                value={done}
                onChange={(e) => edit(e.target.value)}
              />
            </label>
          </fieldset>
        </details>
      )}
      <label>
        Prompt to send
        <textarea
          ref={form}
          rows={mode === "Quick" ? 4 : 7}
          value={custom ?? prompt}
          onChange={(e) =>
            setCustom(e.target.value === prompt ? undefined : e.target.value)
          }
        />
      </label>
      {custom !== undefined && (
        <button
          className="accent"
          type="button"
          onClick={() => setCustom(undefined)}
        >
          Discard manual edits and rebuild prompt
        </button>
      )}
    </div>
  );
}

export function Checks({
  guide,
  receipt,
  patchKey,
  submit,
  busy,
}: {
  guide: Guide;
  receipt?: Check;
  patchKey: string;
  submit: (script: string) => void;
  busy: boolean;
}) {
  const [script, edit] = useState(
    (receipt?.repair && receipt.status === "Failed" && receipt.script) ||
      guide.recipe ||
      receipt?.script ||
      "",
  );
  const [approved, approve] = useState(false);
  return (
    <div className="engineering">
      <p>
        Run /bin/bash -e -o pipefail -s at the project root on a disposable copy
        of the proposed merge · {patchKey.slice(0, 10)}. No Git metadata,
        ignored dependencies or account environment. Include any required setup.
        Five-minute timeout.
      </p>
      <label>
        Check command
        <textarea
          rows={5}
          maxLength={4096}
          placeholder={"npm ci --ignore-scripts\nnpm test"}
          value={script}
          onChange={(e) => {
            edit(e.target.value);
            approve(false);
          }}
        />
      </label>
      <p className="amber">
        Commands and project scripts run with your account’s file and network
        access. Output excerpts are saved locally. Only run trusted code.
      </p>
      <label className="choice">
        <input
          type="checkbox"
          checked={approved}
          onChange={(e) => approve(e.target.checked)}
        />
        Approve this command on this patch once
      </label>
      <button
        className="btn primary"
        disabled={!approved || busy || !script.trim()}
        onClick={() => submit(script)}
      >
        <IconChecks />
        Run approved checks
      </button>
    </div>
  );
}

export function CheckResult({
  receipt,
  patchKey,
  repair,
}: {
  receipt: Check;
  patchKey: string;
  repair?: () => void;
}) {
  const current = receipt.key === patchKey && receipt.status !== "Stale";
  return (
    <details className="checkReport">
      <summary>
        <IconChecks />
        Local checks · {current ? receipt.status : "Stale"} ·{" "}
        {receipt.key.slice(0, 10)} · {receipt.elapsed_ms} ms
      </summary>
      <pre className="command">
        {receipt.script}
        {"\n"}
        {receipt.detail}
      </pre>
      {current && receipt.status === "Failed" && !receipt.repair && repair && (
        <button className="btn" onClick={repair}>
          Fix failed checks
        </button>
      )}
      {receipt.repair && (
        <p>Repair requested. Review the changes and approve a fresh check.</p>
      )}
      {!current && <span>Run checks again for this patch.</span>}
      {current && receipt.status === "Passed" && (
        <span>
          Command exited successfully. Review the output for actual test
          coverage.
        </span>
      )}
    </details>
  );
}

export function Timings({ timing }: { timing: Evidence["timing"] }) {
  if (!timing?.length) return null;
  return (
    <div className="timings">
      <b>Recent runs · elapsed from submission</b>
      {timing.map(({ id, kind, status, elapsed }, index) => (
        <details key={id} open={index === 0}>
          <summary>
            {kind} · {status} · {elapsed.total_ms.toLocaleString()} ms
          </summary>
          {Object.entries({
            "Slot acquired": elapsed.queue_ms,
            "Provider ready": elapsed.ready_ms,
            "First activity": elapsed.first_ms,
          }).map(
            ([label, n]) =>
              n != null && (
                <div className="line" key={label}>
                  {label}
                  <span className="push">{n.toLocaleString()} ms</span>
                </div>
              ),
          )}
        </details>
      ))}
    </div>
  );
}
