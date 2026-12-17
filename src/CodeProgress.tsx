import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconRefresh } from "@tabler/icons-react";
import { Diff } from "./Diff";
import { active, type Task } from "./model";

type Report = {
  files: {
    path: string;
    added: number | null;
    removed: number | null;
    kind: string;
  }[];
  selected: string | null;
  patch: string;
  notice: string | null;
};

export function CodeProgress({ task }: { task: Task }) {
  const [data, set] = useState<Report>();
  const [file, choose] = useState<string | null>(null);
  const [error, fail] = useState("");
  const [revision, refresh] = useState(0);
  const running =
    active(task) || task.status === "Detached" || task.status === "Stopping";
  useEffect(() => {
    let closed = false,
      timer: number | undefined;
    async function load() {
      try {
        const report = await invoke<Report>("code_progress", {
          id: task.id,
          file,
        });
        if (closed) return;
        set(report);
        fail("");
      } catch (e) {
        if (closed) return;
        fail(String(e));
        set(undefined);
      }
      if (running) timer = window.setTimeout(load, 2000);
    }
    load();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, [task.id, task.status, running, file, revision]);
  return (
    <section className="progressDrawer">
      <div className="line">
        <strong className="clip grow" title={task.title}>
          {task.title}
        </strong>
        {running && <small className="accent">Live · 2s</small>}
        <button
          className="ic"
          aria-label="Refresh code progress"
          title="Refresh code progress"
          onClick={() => refresh((v) => v + 1)}
        >
          <IconRefresh />
        </button>
      </div>
      <small>
        {task.local
          ? "Files modified since the latest turn began, including edits by other apps. Hidden and build folders are skipped."
          : "Workspace changes since " +
            task.base.slice(0, 8) +
            " · Includes uncommitted files"}
      </small>
      {error ? (
        <p role="alert">{error}</p>
      ) : !data ? (
        <p>Checking files…</p>
      ) : (
        <>
          {data.notice && <small className="amber">{data.notice}</small>}
          {data.files.length === 0 ? (
            <p>No visible changes yet.</p>
          ) : (
            <>
              <div
                className="codeFiles"
                role="group"
                aria-label="Changed files"
              >
                {data.files.map((f) => (
                  <button
                    key={f.path}
                    title={f.path}
                    aria-pressed={data.selected === f.path}
                    onClick={() => choose(f.path)}
                  >
                    <span className="clip grow">{f.path}</span>
                    {f.kind !== "Changed" && <small>{f.kind}</small>}
                    {f.added !== null && (
                      <span className="green">+{f.added}</span>
                    )}
                    {f.removed !== null && (
                      <span className="red">−{f.removed}</span>
                    )}
                  </button>
                ))}
              </div>
              <strong className="clip" title={data.selected ?? ""}>
                {data.selected}
              </strong>
              {data.patch &&
                (task.local ? (
                  <pre className="localPreview">{data.patch}</pre>
                ) : (
                  <div className="diff column">
                    <Diff key={data.selected} patch={data.patch} />
                  </div>
                ))}
            </>
          )}
        </>
      )}
    </section>
  );
}
