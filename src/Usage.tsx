import { useEffect, useRef, useState } from "react";
import {
  IconAdjustments,
  IconArrowsSort,
  IconBrandOpenai,
  IconBrandClaude,
  IconChevronRight,
  IconGauge,
  IconRefresh,
} from "@tabler/icons-react";
import { invoke } from "@tauri-apps/api/core";
import {
  active,
  quotaWindow,
  providerName,
  resetIn,
  usage,
  type Snapshot,
  type Task,
} from "./model";

function MeterBar({ percent, left }: { percent: number; left: boolean }) {
  return (
    <span className={"bar progress" + (percent >= 90 ? " near" : "")}>
      <i
        className="progress-bar"
        style={{
          width:
            (left ? Math.max(0, 100 - percent) : Math.min(100, percent)) + "%",
        }}
      />
    </span>
  );
}

const compact = new Intl.NumberFormat(undefined, {
  notation: "compact",
  maximumFractionDigits: 1,
});
export function Usage({
  data,
  task,
  open,
  refresh,
}: {
  data: Snapshot;
  task?: Task;
  open: (title: string) => void;
  refresh: () => Promise<void>;
}) {
  const [mode, show] = useState<"closed" | "peek" | "pinned">("closed");
  const [left, toggle] = useState(false);
  const [now, tick] = useState(Date.now);
  const [loading, setLoading] = useState(false);
  const [error, fail] = useState("");
  const dock = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const visible = mode !== "closed";
  const peek = () => {
    if (!visible) {
      tick(Date.now());
      show("peek");
    }
  };
  useEffect(() => {
    if (!visible) return;
    const timer = window.setInterval(() => tick(Date.now()), 15000);
    function outside(e: PointerEvent) {
      if (!dock.current?.contains(e.target as Node)) show("closed");
    }
    function escape(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        if (dock.current?.contains(document.activeElement))
          trigger.current?.focus();
        show("closed");
      }
    }
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", escape, true);
    return () => {
      clearInterval(timer);
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", escape, true);
    };
  }, [visible]);
  const percent = task ? usage(task).percent : null;
  const quotas = data.quotas.filter(
    (q) => q.reset * 1000 > (visible ? now : Date.now()),
  );
  const provider = task?.provider ?? "codex";
  const current = quotas.filter((q) => (q.provider ?? "codex") === provider);
  const highest = current.length
    ? Math.max(...current.map((q) => q.used))
    : null;
  const running = data.tasks.filter(
    (t) => active(t) && t.status !== "Queued",
  ).length;
  const queued = data.tasks.filter((t) => t.status === "Queued").length;
  const display = (pct: number) => (left ? Math.max(0, 100 - pct) : pct) + "%";
  const label = left ? "Left" : "Used";
  async function update() {
    if (loading) return;
    show("pinned");
    fail("");
    setLoading(true);
    try {
      await invoke("refresh_limits");
      await refresh();
      tick(Date.now());
    } catch (e) {
      fail(String(e));
    } finally {
      setLoading(false);
    }
  }
  function settings(name: string) {
    show("closed");
    open(name);
  }
  return (
    <div
      className="usageDock"
      ref={dock}
      onMouseEnter={peek}
      onMouseLeave={() => {
        if (mode === "peek" && !dock.current?.matches(":focus-within"))
          show("closed");
      }}
      onBlur={(e) => {
        if (
          !e.currentTarget.contains(e.relatedTarget as Node) &&
          !e.currentTarget.matches(":hover")
        )
          show("closed");
      }}
    >
      <button
        ref={trigger}
        aria-label={
          "Usage overview · " +
          label +
          (percent !== null ? " · Task " + display(percent) : "") +
          (highest !== null
            ? " · " + providerName(provider) + " " + display(highest)
            : "")
        }
        aria-expanded={visible}
        aria-controls="usage-card"
        className="usageTrigger grow"
        onFocus={peek}
        onClick={() => show(mode === "pinned" ? "closed" : "pinned")}
      >
        <span className="muted">{label}</span>
        {task && (
          <span className={(percent ?? 0) >= 90 ? "amber" : ""}>
            <IconGauge />
            {percent !== null
              ? display(percent)
              : task.tokens === null
                ? "—"
                : compact.format(task.tokens)}
          </span>
        )}
        <span className={(highest ?? 0) >= 90 ? "amber" : ""}>
          {provider === "claude" ? <IconBrandClaude /> : <IconBrandOpenai />}
          {highest === null ? "—" : display(highest)}
        </span>
        {running + queued > 0 && (
          <i
            aria-label={running + " running, " + queued + " queued"}
            className="dot"
          />
        )}
      </button>
      <button
        className="ic"
        title="Refresh usage from Codex"
        aria-label="Refresh Codex usage"
        onClick={update}
        onFocus={peek}
        disabled={loading || !data.provider}
      >
        <IconRefresh className={loading ? "spin" : ""} />
      </button>
      {visible && (
        <div className="usageFlyout">
          <section
            className="usageCard"
            id="usage-card"
            aria-label="Usage details"
          >
            <div className="line">
              <b>Account usage</b>
              <button
                className="push muted"
                onClick={() => toggle(!left)}
                aria-label={left ? "Show used" : "Show remaining"}
              >
                {label} <IconArrowsSort />
              </button>
            </div>
            {quotas
              .sort(
                (a, b) =>
                  a.name.localeCompare(b.name) ||
                  (a.minutes ?? 0) - (b.minutes ?? 0),
              )
              .map((q) => {
                const window = quotaWindow(q);
                return (
                  <div className="quotaRow" key={q.id}>
                    <div className="line">
                      <b className="clip" title={q.name}>
                        {providerName(q.provider)} ·{" "}
                        {["codex", "claude"].includes(q.name.toLowerCase())
                          ? ""
                          : q.name + " · "}
                        {window === "7d" ? "Weekly" : window}
                      </b>
                      <span
                        className="muted"
                        title={new Date(q.reset * 1000).toLocaleString()}
                      >
                        · resets in {resetIn(q.reset, now)}
                      </span>
                      <b className="push">{display(q.used)}</b>
                    </div>
                    <MeterBar left={left} percent={q.used} />
                  </div>
                );
              })}
            {loading ? (
              <p role="status">Checking Codex usage…</p>
            ) : error ? (
              <p role="alert" className="amber">
                {error}
              </p>
            ) : !quotas.length ? (
              <p>
                {data.provider
                  ? "Use refresh to request account limits from Codex."
                  : "Codex usage unavailable."}
              </p>
            ) : null}
            {provider === "claude" && !current.length && (
              <p>Claude usage appears when reported during a turn.</p>
            )}
            {data.resets != null && (
              <p>
                Codex · {data.resets} {data.resets === 1 ? "reset" : "resets"}{" "}
                available
              </p>
            )}
            {task && (
              <button
                className="taskMeter"
                onClick={() => settings("Task usage")}
              >
                <span className="line">
                  <IconGauge />
                  Task tokens{" "}
                  <b className="push">
                    {percent === null
                      ? (task.tokens?.toLocaleString() ?? "Unknown")
                      : display(percent)}
                  </b>
                  <IconChevronRight />
                </span>
                {percent !== null && <MeterBar left={left} percent={percent} />}
                <span className="small">
                  {task.tokens?.toLocaleString() ?? "Unknown"} used ·{" "}
                  {task.budget
                    ? task.budget.toLocaleString() + " limit"
                    : "No limit"}
                </span>
              </button>
            )}
            <button
              className="queueInfo"
              onClick={() => settings("Parallel tasks")}
              aria-label="Parallel tasks"
            >
              <i className="dot" />
              {running} / {data.concurrency} running
              <span className="push">{queued} queued</span>
              <IconAdjustments />
            </button>
          </section>
        </div>
      )}
    </div>
  );
}
