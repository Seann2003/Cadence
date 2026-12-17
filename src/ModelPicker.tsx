import { ProviderIcon } from "./ProviderIcon";
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  IconBolt,
  IconBoltFilled,
  IconChevronDown,
  IconCheck,
  IconRefresh,
  IconSearch,
  IconShieldCheck,
  IconStar,
  IconStarFilled,
} from "@tabler/icons-react";
import { providerName, type Task, type Harness } from "./model";
import { modeName } from "./Settings";
import "./composer.css";

type Model = {
  id: string;
  label: string;
  efforts: string[];
  default_effort: string | null;
  fast: boolean;
  preferred: boolean;
};
type Choice = {
  provider: string;
  model: string;
  effort: string | null;
  fast: boolean;
};
const catalogs = new Map<string, Model[]>();
export function clearModelCatalog(provider: string) {
  catalogs.delete(provider);
}
const key = "cadence.favoriteModels";
function favorites() {
  try {
    const a = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(a)
      ? a.filter((v): v is string => typeof v === "string")
      : [];
  } catch {
    return [] as string[];
  }
}
const effortName = (s: string) =>
  s === "xhigh" ? "Extra high" : s[0].toUpperCase() + s.slice(1);
export function modelLabel(t: Task) {
  if (!t.model) return providerName(t.provider) + " default";
  const name = catalogs.get(t.provider)?.find((m) => m.id === t.model)?.label;
  if (t.provider !== "codex") return name || effortName(t.model);
  return (name || t.model)
    .replace(/^gpt-/i, "")
    .replace(/-([a-z])/gi, (_, l: string) => " " + l.toUpperCase());
}

export function ModelPicker({
  providers,
  task,
  disabled,
  refresh,
  permissions,
  setup,
}: {
  setup: () => void;
  providers: Harness[];
  task: Task;
  disabled: boolean;
  refresh: () => Promise<void>;
  permissions: () => void;
}) {
  const [visible, show] = useState(false);
  const [provider, browse] = useState(task.provider);
  const [rows, load] = useState<Model[]>([]);
  const [query, search] = useState("");
  const [starred, star] = useState<string[]>(favorites);
  const [onlyStars, filter] = useState(false);
  const [cursor, move] = useState(0);
  const [busy, saving] = useState(false);
  const [loading, wait] = useState(false);
  const [error, fail] = useState("");
  const [revision, reload] = useState(0);
  const trigger = useRef<HTMLButtonElement>(null),
    panel = useRef<HTMLDivElement>(null),
    input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (disabled) show(false);
  }, [disabled]);
  function close() {
    show(false);
    trigger.current?.focus();
  }
  useEffect(() => {
    if (!visible) return;
    let cancel = false;
    const prev = catalogs.get(provider);
    load(prev ?? []);
    fail("");
    wait(!prev);
    input.current?.focus();
    if (!prev)
      invoke<Model[]>("list_models", { provider })
        .then((items) => {
          catalogs.set(provider, items);
          if (!cancel) load(items);
        })
        .catch((e) => {
          if (!cancel) fail(String(e));
        })
        .finally(() => {
          if (!cancel) wait(false);
        });
    return () => {
      cancel = true;
    };
  }, [visible, provider, revision]);
  useEffect(() => {
    if (!visible) return;
    function outside(e: Event) {
      if (
        !panel.current?.contains(e.target as Node) &&
        !trigger.current?.contains(e.target as Node)
      )
        show(false);
    }
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [visible]);
  const isStar = (m: Model) => starred.includes(provider + "/" + m.id);
  const options = rows.filter(
    (m) =>
      (!onlyStars || isStar(m)) &&
      (m.label + " " + m.id).toLowerCase().includes(query.trim().toLowerCase()),
  );
  const selected =
    provider === task.provider
      ? rows.find((m) => (task.model ? m.id === task.model : m.preferred))
      : undefined;
  const current = options[cursor] ?? options[0];
  const same = current && selected?.id === current.id;
  const fast = !!same && task.fast;
  useEffect(() => {
    if (visible)
      panel.current
        ?.querySelector('[data-cursor="true"]')
        ?.scrollIntoView({ block: "nearest" });
  }, [cursor, visible, rows]);
  useEffect(() => {
    if (visible && !query && !onlyStars)
      move(Math.max(0, rows.indexOf(selected!)));
  }, [visible, rows, selected, onlyStars, query]);
  async function choose(
    m: Model,
    effort: string | null,
    fast: boolean,
    finish = false,
  ) {
    if (disabled || busy || loading) return;
    const choice: Choice = { provider, model: m.id, effort, fast };
    saving(true);
    fail("");
    try {
      await invoke("choose_model", { id: task.id, choice });
      await refresh();
      if (finish) close();
    } catch (e) {
      fail(String(e));
    } finally {
      saving(false);
    }
  }
  function select(m: Model, finish = false) {
    const same = m.id === selected?.id;
    return choose(
      m,
      same ? task.effort : m.default_effort,
      same && task.fast,
      finish,
    );
  }
  useEffect(() => {
    if (!visible) return;
    function keydown(e: KeyboardEvent) {
      if (e.isComposing) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
        return;
      }
      if (e.metaKey && /^[1-9]$/.test(e.key)) {
        e.preventDefault();
        e.stopPropagation();
        const m = options[Number(e.key) - 1];
        if (m) select(m, true);
        return;
      }
      if (e.target !== input.current) return;
      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
        e.preventDefault();
        if (options.length)
          move(
            (cursor + (e.key === "ArrowDown" ? 1 : -1) + options.length) %
              options.length,
          );
      }
      if (e.key === "Enter" && current) {
        e.preventDefault();
        select(current, true);
      }
    }
    window.addEventListener("keydown", keydown, true);
    return () => window.removeEventListener("keydown", keydown, true);
  });
  function tab(p: string) {
    browse(p);
    filter(false);
    search("");
    move(0);
    load(catalogs.get(p) ?? []);
    input.current?.focus();
  }
  const selectedEffort = same
    ? (task.effort ?? current?.default_effort)
    : current?.default_effort;
  const label = modelLabel(task);
  return (
    <>
      <button
        ref={trigger}
        className="modelTrigger"
        aria-label={
          "Choose model · " +
          label +
          (task.effort ? " · " + effortName(task.effort) : "")
        }
        aria-expanded={visible}
        disabled={disabled}
        onClick={() => {
          if (visible) {
            close();
            return;
          }
          tab(task.provider);
          show(true);
        }}
      >
        <ProviderIcon provider={task.provider} />
        <span className="clip">{label}</span>
        {task.effort && (
          <span className="effort">{effortName(task.effort)}</span>
        )}
        {task.fast && <IconBoltFilled className="accent" />}
        <IconChevronDown className="modelArrow" />
      </button>
      {visible && !disabled && (
        <div
          ref={panel}
          role="dialog"
          aria-label="Choose a model"
          className="modelPanel"
        >
          <div className="pickerGrid">
            <div className="pickerRail">
              <button
                title="Favorite models"
                aria-label="Favorite models"
                aria-pressed={onlyStars}
                onClick={() => {
                  filter(!onlyStars);
                  search("");
                  move(0);
                  input.current?.focus();
                }}
              >
                <IconStarFilled />
              </button>
              {providers.map(({ id: p }) => {
                const locked = task.has_thread && task.provider !== p;
                return (
                  <button
                    key={p}
                    className={p}
                    disabled={locked || busy}
                    title={
                      locked
                        ? "Start a new task to change the session provider"
                        : providerName(p)
                    }
                    aria-label={providerName(p) + " models"}
                    aria-pressed={p === provider && !onlyStars}
                    onClick={() => tab(p)}
                  >
                    <ProviderIcon provider={p} />
                  </button>
                );
              })}
              <button
                className="reloadCatalog"
                title="Refresh models"
                aria-label="Refresh models"
                disabled={loading || busy}
                onClick={() => {
                  catalogs.delete(provider);
                  reload((n) => n + 1);
                }}
              >
                <IconRefresh />
              </button>
            </div>
            <div className="modelList">
              <div className="pickerHeading">
                <IconSearch />
                <input
                  ref={input}
                  value={query}
                  aria-label="Search models"
                  aria-controls="available-models"
                  aria-activedescendant={
                    current ? "model-" + cursor : undefined
                  }
                  onChange={(e) => {
                    search(e.target.value);
                    move(0);
                  }}
                  placeholder="Search models…"
                />
              </div>
              <div className="modelScroll" id="available-models">
                {loading ? (
                  <p role="status">Checking {providerName(provider)} models…</p>
                ) : !options.length && !error ? (
                  <p>
                    {onlyStars
                      ? "Star a model to save it here."
                      : "No matching models."}
                  </p>
                ) : (
                  options.map((m, i) => {
                    const checked = m.id === selected?.id;
                    return (
                      <div
                        key={m.id}
                        data-cursor={current === m}
                        className="modelRow"
                      >
                        <button
                          id={"model-" + i}
                          aria-pressed={checked}
                          aria-label={m.label}
                          onFocus={() => move(i)}
                          onClick={() => {
                            move(i);
                            select(m);
                          }}
                        >
                          <ProviderIcon provider={provider} />
                          <span className="clip">{m.label}</span>
                          {checked && <IconCheck className="accent" />}
                          {i < 9 && <kbd>⌘{i + 1}</kbd>}
                        </button>
                        <button
                          className="favorite"
                          title={isStar(m) ? "Remove favorite" : "Add favorite"}
                          aria-pressed={isStar(m)}
                          onClick={() => {
                            const id = provider + "/" + m.id;
                            const next = isStar(m)
                              ? starred.filter((v) => v !== id)
                              : [...starred, id];
                            star(next);
                            try {
                              localStorage.setItem(key, JSON.stringify(next));
                            } catch {
                              fail("Could not save favorites locally.");
                            }
                          }}
                        >
                          {isStar(m) ? <IconStarFilled /> : <IconStar />}
                        </button>
                      </div>
                    );
                  })
                )}
              </div>
            </div>
            <div className="reasonList">
              <div className="pickerHeading">
                Reasoning{" "}
                <span className="clip">
                  {current?.label.replace(/^GPT-/, "")}
                </span>
              </div>
              <div className="modelScroll">
                {current?.efforts.map((e) => (
                  <button
                    key={e}
                    aria-pressed={same && e === selectedEffort}
                    onClick={() => choose(current, e, fast, true)}
                  >
                    {effortName(e)}
                    {e === current.default_effort && <small>Default</small>}
                    {same && e === selectedEffort && <IconCheck />}
                  </button>
                ))}
                {current && !current.efforts.length && <p>Provider managed</p>}
              </div>
            </div>
          </div>
          {error && (
            <div className="pickerError" role="alert">
              {error}{" "}
              <button
                className="accent"
                onClick={() => {
                  close();
                  setup();
                }}
              >
                Agent setup
              </button>
            </div>
          )}
          <div className="pickerBottom">
            <div className="speed">
              <button
                aria-pressed={!fast}
                disabled={busy || !current}
                onClick={() =>
                  current && choose(current, selectedEffort ?? null, false)
                }
              >
                Standard
              </button>
              <button
                aria-pressed={fast}
                title="Fast may use more credits"
                disabled={busy || !current?.fast}
                onClick={() =>
                  current && choose(current, selectedEffort ?? null, true)
                }
              >
                <IconBolt />
                Fast
              </button>
            </div>
            <button
              className="muted"
              onClick={() => {
                close();
                permissions();
              }}
            >
              <IconShieldCheck />
              {modeName(task.mode)}
            </button>
          </div>
        </div>
      )}
    </>
  );
}
