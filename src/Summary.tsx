import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconRefresh } from "@tabler/icons-react";
import { Reply } from "./Conversation";
import { providerName, type Task } from "./model";

// Summaries cost a provider call, so reuse one until the chat changes.
const cache = new Map<string, { at: number | null; text: string }>();

export function ChatSummary({ task }: { task: Task }) {
  const fresh = cache.get(task.id);
  const [text, setText] = useState(
    fresh?.at === task.last_message_id ? fresh.text : "",
  );
  const [error, fail] = useState("");
  const [round, again] = useState(0);
  const loading = !text && !error;
  useEffect(() => {
    if (text && round === 0) return;
    let ignore = false;
    setText("");
    fail("");
    const at = task.last_message_id;
    invoke<string>("summarize_task", { id: task.id })
      .then((summary) => {
        cache.set(task.id, { at, text: summary });
        if (!ignore) setText(summary);
      })
      .catch((e) => {
        if (!ignore) fail(String(e));
      });
    return () => {
      ignore = true;
    };
  }, [task.id, round]);
  return (
    <div className="chatSummary">
      {loading && (
        <p className="muted" role="status">
          Asking {providerName(task.provider)} to summarize this chat…
        </p>
      )}
      {error && (
        <p className="amber" role="alert">
          {error}
        </p>
      )}
      {text && <Reply body={text} />}
      <p className="small">
        Written by {providerName(task.provider)} from this chat's messages, in a
        separate request with no tools. The chat itself is unchanged.
      </p>
      <button
        className="btn"
        disabled={loading}
        onClick={() => again((n) => n + 1)}
      >
        <IconRefresh />
        Summarize again
      </button>
    </div>
  );
}
