import { ProviderIcon } from "./ProviderIcon";
import { useEffect, useRef, useState } from "react";
import {
  IconAdjustments,
  IconArrowsSort,
  IconChevronRight,
  IconGauge,
  IconInfoCircle,
  IconRefresh,
} from "@tabler/icons-react";
import { contextPercent, spendLabel } from "./Metering";
import { invoke } from "@tauri-apps/api/core";
import {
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
  const provider = task?.provider ?? data.providers[0]?.id ?? "";
  const harness = data.providers.find((h) => h.id === provider);
  const enabled = harness?.version && harness.quota;
  const meter = task && data.meters?.[task.id];
  const context = contextPercent(meter);
  const current = quotas.filter((q) => q.provider === provider);
  const highest = current.length
    ? Math.max(...current.map((q) => q.used))
    : null;
  const { used, detached, uncertain } = data.slots;
  const queued = data.tasks.filter((t) => t.status === "Queued").length;
  const display = (pct: number) => (left ? Math.max(0, 100 - pct) : pct) + "%";
  const label = left ? "Left" : "Used";
  async function update() {
    if (loading) return;
    show("pinned");
    fail("");
    setLoading(true);
    try {
      await invoke("refresh_limits", { provider });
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
          <ProviderIcon provider={provider} />
          {highest === null ? "—" : display(highest)}
        </span>
        {used + queued > 0 && (
          <i
            aria-label={used + " slots in use, " + queued + " queued"}
            className="dot"
          />
        )}
      </button>
      <button
        className="ic"
        title={"Refresh usage from " + providerName(provider)}
        aria-label={"Refresh " + providerName(provider) + " usage"}
        onClick={update}
        onFocus={peek}
        disabled={loading || !enabled}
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
                className="ic"
                title="Provider and privacy"
                aria-label="Provider and privacy"
                onClick={() => settings("Provider and privacy")}
              >
                <IconInfoCircle />
              </button>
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
                        {data.providers.some(
                          (h) => h.id === q.name.toLowerCase(),
                        )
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
              <p role="status">Checking {providerName(provider)} usage…</p>
            ) : error ? (
              <p role="alert" className="amber">
                {error}
              </p>
            ) : !current.length ? (
              <p>
                {enabled
                  ? "Use refresh to request account limits from " +
                    providerName(provider) +
                    "."
                  : providerName(provider) + " usage unavailable."}
              </p>
            ) : null}
            {provider === "codex" && data.resets != null && (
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
                <span className="line">
                  Conversation context
                  <b
                    className={
                      "push" +
                      (context != null && context >= 90 ? " amber" : "")
                    }
                  >
                    {context == null ? "Unknown" : display(context)}
                  </b>
                </span>
                {context != null && <MeterBar left={left} percent={context} />}
                <span className="small">
                  Estimated cost · {spendLabel(meter)}
                </span>
                {meter?.at_cap && (
                  <span className="amber">Paused at spending limit</span>
                )}
              </button>
            )}
            <button
              className="queueInfo"
              onClick={() => settings("Parallel tasks")}
              aria-label="Parallel tasks"
            >
              <i className="dot" />
              {used} / {data.concurrency} slots in use
              <span className="push">{queued} queued</span>
              <IconAdjustments />
            </button>
            {detached + uncertain > 0 && (
              <p className="amber">
                {detached} detached · {uncertain} awaiting verification
              </p>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
