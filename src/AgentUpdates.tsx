import { providerIcon } from "./ProviderIcon";
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconRefresh } from "@tabler/icons-react";
import { providerName, type Snapshot } from "./model";
import { clearModelCatalog } from "./ModelPicker";

type Agent = string;
type Release = {
  version?: string;
  error?: string;
  selected?: boolean;
  status?: string;
};

export async function installAgent(provider: string, release: string) {
  await invoke("update_agent", { provider, release, confirmed: true });
  clearModelCatalog(provider);
}

export function updatesLocked(data: Snapshot) {
  return (
    data.checking ||
    data.slots.used > 0 ||
    data.tasks.some((t) => t.status === "Queued")
  );
}

export function AgentUpdates({
  data,
  busy,
  perform,
}: {
  data: Snapshot;
  busy: boolean;
  perform: (f: () => Promise<void>) => Promise<void>;
}) {
  const agents = data.providers.map((h) => h.id);
  const [rows, set] = useState<Partial<Record<Agent, Release>>>({});
  const [check, retry] = useState(0);
  const current = (agent: Agent) =>
    data.providers.find((h) => h.id === agent)?.version;
  const [confirm, review] = useState(false);
  const [finished, done] = useState(false);
  const selected = agents.filter((name) => rows[name]?.selected);
  const locked = updatesLocked(data);
  function change(agent: Agent, row: Release) {
    set((prev) => ({ ...prev, [agent]: { ...prev[agent], ...row } }));
  }
  useEffect(() => {
    let stale = false;
    set({});
    done(false);
    for (const provider of agents) {
      invoke<string>("agent_release", { provider })
        .then((version) => {
          if (!stale) change(provider, { version });
        })
        .catch((e) => {
          if (!stale) change(provider, { error: String(e) });
        });
    }
    return () => {
      stale = true;
    };
  }, [check]);
  const newer = (agent: Agent) => {
    const installed = current(agent),
      next = rows[agent]?.version;
    return (
      !!next &&
      (!installed || next.localeCompare(installed, "en", { numeric: true }) > 0)
    );
  };
  const targets = selected.filter(newer);
  function install() {
    perform(async () => {
      for (const provider of targets) {
        const release = rows[provider]?.version;
        if (!release) continue;
        change(provider, {
          status: "Downloading and verifying…",
          error: undefined,
        });
        try {
          await installAgent(provider, release);
          change(provider, {
            selected: false,
            status: "Installed and verified",
          });
        } catch (e) {
          change(provider, {
            selected: false,
            status: undefined,
            error: String(e),
          });
        }
      }
      review(false);
      done(true);
    });
  }
  return (
    <section className="agentUpdates">
      <p>
        {confirm
          ? "Install the selected coding agents on this Mac?"
          : "Choose which coding agents to update for Cadence on this Mac."}
      </p>
      {agents.map((agent) => {
        const row = rows[agent],
          available = newer(agent),
          Icon = providerIcon(agent);
        if (confirm && !selected.includes(agent) && !row?.status && !row?.error)
          return null;
        return (
          <div className="updateRow" key={agent}>
            <label className="choice">
              {!confirm && (
                <input
                  type="checkbox"
                  checked={!!row?.selected && available}
                  disabled={busy || locked || !available}
                  onChange={(e) => {
                    done(false);
                    change(agent, { selected: e.target.checked });
                  }}
                />
              )}
              <Icon />
              {providerName(agent)}
              <small className="push">
                {current(agent) ?? "Unavailable"}
                {available ? " → " + row?.version : ""}
              </small>
            </label>
            {row?.error ? (
              <small role="alert" className="red">
                {row.error}
              </small>
            ) : (
              <small>
                {row?.status ??
                  (!row?.version
                    ? "Checking release…"
                    : available
                      ? "Update available"
                      : "Up to date")}
              </small>
            )}
          </div>
        );
      })}
      <p>
        Cadence verifies native releases or checks the complete package against
        a pinned release. Your terminal installations stay unchanged.
      </p>
      {locked && (
        <p className="amber">
          Wait for agent checks and active chats to finish.
        </p>
      )}
      <div className="line">
        {confirm ? (
          <button disabled={busy} className="btn" onClick={() => review(false)}>
            Cancel
          </button>
        ) : (
          <button
            className="btn"
            disabled={busy}
            onClick={() => retry((v) => v + 1)}
          >
            <IconRefresh />
            Check again
          </button>
        )}
        {(!finished || targets.length > 0) && (
          <button
            className="btn primary push"
            disabled={busy || locked || !targets.length}
            onClick={() => (confirm ? install() : review(true))}
          >
            {busy ? "Updating…" : confirm ? "Update" : "Review updates"}
          </button>
        )}
      </div>
    </section>
  );
}
