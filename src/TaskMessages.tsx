import { Dropdown } from "./Dropdown";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconSend } from "@tabler/icons-react";
import { providerName, type Snapshot, type Task } from "./model";
import "./taskMessages.css";

export function address(from: Task, to: Task) {
  return {
    source: from.id,
    target: to.id,
    from_provider: from.provider,
    to_provider: to.provider,
  };
}

export function TaskMessages({
  task,
  data,
  busy,
  perform,
  close,
  actionId,
}: {
  task: Task;
  data: Snapshot;
  busy: boolean;
  perform: (f: () => Promise<void>) => void;
  close: () => void;
  actionId: () => string;
}) {
  const peers = data.tasks.filter(
    (t) => t.id !== task.id && t.repo === task.repo,
  );
  const linked = (id: string) =>
    data.links?.some(([from, to]) => from === task.id && to === id) ?? false;
  const [target, setTarget] = useState(
    () => peers.find((t) => linked(t.id))?.id ?? peers[0]?.id,
  );
  const [body, setBody] = useState("");
  const to = peers.find((t) => t.id === target);
  if (!peers.length)
    return (
      <p>
        Create a second task in this project to exchange updates between Claude
        and Codex.
      </p>
    );
  const key =
    to && to.status === "Running" && to.mode !== "dangerous"
      ? data.steering?.[to.id]
      : null;
  return (
    <div className="taskMessages">
      <p>
        From {providerName(task.provider)} · {task.title}
      </p>
      <label>
        Destination
        <Dropdown
          label="Destination"
          disabled={busy}
          value={target}
          onChange={setTarget}
          options={peers.map((t) => ({
            value: t.id,
            label:
              (linked(t.id) ? "✓ " : "") +
              providerName(t.provider) +
              " · " +
              t.title +
              " · " +
              t.status,
          }))}
        />
      </label>
      {to && (
        <>
          <label className="shareReplies">
            <input
              type="checkbox"
              checked={linked(to.id)}
              disabled={busy}
              onChange={(e) => {
                const enabled = e.target.checked;
                perform(() =>
                  invoke("link_task", { address: address(task, to), enabled }),
                );
              }}
            />
            Share final replies with this task
          </label>
          <p>
            When enabled, each successful run shares its final reply in this
            direction. Both conversations keep a copy. Eligible running tasks
            receive updates as context, which may use credits. Claude may
            process them in a follow-up turn.
          </p>
          <label>
            One-time update
            <textarea
              className="form-control"
              rows={4}
              value={body}
              maxLength={16000}
              placeholder="Share a finding or progress update…"
              onChange={(e) => setBody(e.target.value)}
            />
          </label>
          <p>
            {key
              ? "Send to the running " +
                providerName(to.provider) +
                " task. If it can’t receive the update, Cadence will save it locally."
              : "This update will stay in the recipient’s conversation. It won’t start a run."}
          </p>
          <button
            className="btn primary"
            disabled={busy || !body.trim()}
            onClick={() =>
              perform(async () => {
                await invoke("send_update", {
                  address: address(task, to),
                  key: key ?? null,
                  body,
                  action: actionId(),
                });
                close();
              })
            }
          >
            <IconSend />
            {key ? "Send update" : "Save to conversation"}
          </button>
        </>
      )}
    </div>
  );
}
