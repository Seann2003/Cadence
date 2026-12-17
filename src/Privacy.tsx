import { ProviderIcon } from "./ProviderIcon";
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { IconNetwork } from "@tabler/icons-react";
import { providerName } from "./model";
import "./privacy.css";

type Observation = {
  inspected: number;
  skipped: number;
  peers: [string, string][];
};

export function Privacy() {
  const [sample, setSample] = useState<Observation>();
  const [error, setError] = useState("");
  useEffect(() => {
    let closed = false;
    let timer: number;
    async function update() {
      try {
        const next = await invoke<Observation>("connections");
        if (!closed) {
          setSample(next);
          setError("");
        }
      } catch (reason) {
        if (!closed) setError(String(reason));
      }
      if (!closed) timer = window.setTimeout(update, 4000);
    }
    update();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  }, []);

  return (
    <section className="privacy" aria-label="Provider connections">
      <div className="line">
        <IconNetwork />
        <b>Connected peers</b>
        <span className="push small">TCP · every 4s</span>
      </div>
      <div role="status">
        {error ? (
          <p className="amber">{error}</p>
        ) : !sample ? (
          <p>Checking connections…</p>
        ) : (
          <>
            {sample.peers.length ? (
              <ul>
                {sample.peers.map(([provider, peer]) => (
                  <li key={provider + peer} className="line">
                    <ProviderIcon provider={provider} />
                    {providerName(provider)}
                    <code className="push">{peer}</code>
                  </li>
                ))}
              </ul>
            ) : (
              <p>
                {sample.inspected
                  ? "No established connections observed."
                  : sample.skipped
                    ? "No verified provider process to inspect."
                    : "No active task provider to inspect."}
              </p>
            )}
            {(sample.inspected > 0 || sample.skipped > 0) && (
              <p className="small">
                {sample.inspected} checked · {sample.skipped} skipped
              </p>
            )}
          </>
        )}
      </div>
      <p>
        Only task provider processes are checked while this panel is open.
        Helpers, UDP and short connections may be missed. A peer address alone
        cannot confirm direction or purpose. No connection history is saved.
      </p>
      <details>
        <summary>Launch settings</summary>
        <p>Codex disables analytics and all three OTLP exporters.</p>
        <p>
          Claude disables nonessential traffic, telemetry, error reporting and
          OpenTelemetry. Managed policies can still apply.
        </p>
        <p>Kimi uses a restricted tool list and disables CLI telemetry.</p>
        <p>
          Cursor runs with a private configuration. Account privacy settings
          apply. Cadence cannot verify Cursor telemetry suppression.
        </p>
      </details>
    </section>
  );
}
