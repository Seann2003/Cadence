import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconArrowRight, IconX } from "@tabler/icons-react";
import type { Task } from "./model";
import "./metering.css";

export type Meter = {
  used: number | null;
  capacity: number | null;
  generation: number;
  warn: boolean;
  rate_micros: number | null;
  limit_cents: number | null;
  estimate: number | null;
  at_cap: boolean;
};

type Perform = (f: () => Promise<void>) => Promise<void>;

const usd = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 6,
});

export function spendLabel(meter?: Meter) {
  const amount = meter?.estimate;
  const formatted =
    amount == null
      ? "Unknown"
      : amount > 0 && amount < 0.000001
        ? "<$0.000001"
        : usd.format(amount);
  return (
    formatted +
    (meter?.limit_cents ? " of " + usd.format(meter.limit_cents / 100) : "")
  );
}

export function contextPercent(meter?: Meter) {
  if (!meter?.capacity || meter.used == null) return null;
  return Math.min(100, Math.floor((100 * meter.used) / meter.capacity));
}

export function Metering({
  task,
  meter,
  busy,
  perform,
}: {
  task: Task;
  meter?: Meter;
  busy: boolean;
  perform: Perform;
}) {
  const [limit, setLimit] = useState(
    meter?.limit_cents == null ? "" : String(meter.limit_cents / 100),
  );
  const [saved, setSaved] = useState(false);
  const percent = contextPercent(meter);
  return (
    <>
      <p>
        Conversation context ·{" "}
        {percent == null ? (
          "Unknown"
        ) : (
          <span className={percent >= 90 ? "amber" : ""}>
            {percent}% used · {meter!.used!.toLocaleString()} of{" "}
            {meter!.capacity!.toLocaleString()} tokens
          </span>
        )}
      </p>
      <details className="spendSettings" open={meter?.at_cap || undefined}>
        <summary>Estimated cost · {spendLabel(meter)}</summary>
        {meter?.at_cap && (
          <p className="amber" role="status">
            Spending limit reached. New turns and reviews are paused.
          </p>
        )}
        <p>
          API equivalent for all reported task tokens, including reviews. Your
          subscription may bill differently. When a provider omits pricing, the
          rate below applies to all unpriced tokens, including earlier turns.
        </p>
        <form
          onChange={() => setSaved(false)}
          onSubmit={(event) => {
            event.preventDefault();
            const rate = String(new FormData(event.currentTarget).get("rate"));
            perform(async () => {
              await invoke("set_spending", {
                id: task.id,
                rateMicros: rate ? Math.round(Number(rate) * 1_000_000) : null,
                limitCents: limit ? Math.round(Number(limit) * 100) : null,
              });
              setSaved(true);
            });
          }}
        >
          <label>
            Fallback USD per million tokens
            <input
              name="rate"
              className="form-control"
              type="number"
              step="0.000001"
              min="0.000001"
              max="1000000"
              defaultValue={
                meter?.rate_micros == null ? "" : meter.rate_micros / 1_000_000
              }
              placeholder="Unknown"
              required={!!limit}
            />
          </label>
          <label>
            Estimated spending limit · USD
            <input
              name="spend"
              className="form-control"
              type="number"
              step="0.01"
              min="0.01"
              max="1000000"
              value={limit}
              onChange={(e) => setLimit(e.target.value)}
              placeholder="No limit"
            />
          </label>
          <p>
            A limit requires a fallback rate. Running turns can exceed it. Leave
            the limit blank to remove it.
          </p>
          <button className="btn" disabled={busy}>
            Save spending settings
          </button>
          {saved && (
            <span className="small" role="status">
              {" "}
              Saved
            </span>
          )}
        </form>
      </details>
    </>
  );
}

export function ContextWarning({
  id,
  meter,
  perform,
  open,
}: {
  id: string;
  meter?: Meter;
  perform: Perform;
  open: (name: string) => void;
}) {
  const dismiss = () =>
    perform(() =>
      invoke("dismiss_context", { id, generation: meter?.generation }),
    );
  useEffect(() => {
    if (!meter?.warn) return;
    function escape(event: KeyboardEvent) {
      if (event.key === "Escape" && !event.defaultPrevented) dismiss();
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [meter?.warn, meter?.generation, id]);
  if (!meter?.warn || meter.used == null || !meter.capacity) return null;
  return (
    <div id="notice" className="alert" role="status">
      <div className="line amber">
        <b>
          {meter.used >= meter.capacity
            ? "Context window full"
            : "Low conversation context"}
        </b>
        <button
          className="ic"
          aria-label="Dismiss context warning"
          onClick={dismiss}
        >
          <IconX />
        </button>
      </div>
      <p>
        {Math.max(0, meter.capacity - meter.used).toLocaleString()} tokens left
        in the last reported context window.
      </p>
      <button
        className="accent"
        onClick={() => {
          open("Task usage");
          dismiss();
        }}
      >
        View usage <IconArrowRight />
      </button>
    </div>
  );
}
