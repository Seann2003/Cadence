import { useEffect, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { IconCircleCheck, IconRefresh } from "@tabler/icons-react";
import { installAgent, updatesLocked } from "./AgentUpdates";
import { clearModelCatalog } from "./ModelPicker";
import { ProviderIcon } from "./ProviderIcon";
import type { Harness, Snapshot } from "./model";

const accounts = {
  login: "Saved login",
  key: "API key configured",
  missing: "No login detected",
  needsModels: "Login or models missing",
  unknown: "Login check unavailable",
};
type Detection = {
  id: string;
  terminal: boolean;
  account: keyof typeof accounts;
  loginCommand: string | null;
  browser: boolean;
};
type Props = {
  data: Snapshot;
  busy: boolean;
  perform: (fn: () => Promise<void>) => Promise<void>;
  close: () => void;
};

export function AgentSetup({ data, busy, perform, close }: Props) {
  const [found, setFound] = useState<Detection[]>();
  const [error, fail] = useState("");
  const [expanded, expand] = useState("");
  const [revision, rescan] = useState(0);
  const [release, review] = useState("");
  const [pending, wait] = useState("");
  const [code, match] = useState("");
  const versions = JSON.stringify(data.providers.map((h) => [h.id, h.version]));
  useEffect(() => {
    if (data.checking) return;
    let stale = false;
    invoke<Detection[]>("agent_setup")
      .then((rows) => {
        if (!stale) {
          setFound(rows);
          fail("");
        }
      })
      .catch((e) => {
        if (!stale) fail(String(e));
      });
    return () => {
      stale = true;
    };
  }, [versions, data.checking, revision]);
  const checking = data.checking || (!found && !error);
  const locked = updatesLocked(data);
  function configure(id: string) {
    expand(id === expanded ? "" : id);
    review("");
  }
  function signIn(provider: string) {
    perform(async () => {
      wait("login");
      match("");
      const channel = new Channel<string>();
      channel.onmessage = match;
      try {
        await invoke("sign_in_agent", { provider, channel });
        clearModelCatalog(provider);
        expand("");
      } finally {
        wait("");
        rescan((v) => v + 1);
      }
    });
  }
  function install(provider: string) {
    perform(async () => {
      wait("install");
      try {
        await installAgent(provider, release);
        review("");
      } finally {
        wait("");
      }
    });
  }
  const rows = data.providers.map((h) => {
    const info = found?.find((row) => row.id === h.id);
    const saved = info?.account === "login" || info?.account === "key";
    return {
      h,
      info,
      saved,
      detected: !!h.version || !!info?.terminal || saved,
    };
  });
  function details(h: Harness, info?: Detection) {
    if (h.checking || !info) return null;
    if (!h.version)
      return (
        <>
          <p>{h.error}</p>
          <p>
            This installation is private to Cadence. Your terminal tools stay
            unchanged.
          </p>
          {locked && (
            <p>Wait for checks and chats to finish before installing.</p>
          )}
          {release ? (
            <div className="line">
              <button
                className="btn"
                disabled={busy}
                onClick={() => review("")}
              >
                Cancel
              </button>
              <button
                className="btn primary push"
                disabled={busy || locked}
                onClick={() => install(h.id)}
              >
                {pending === "install"
                  ? "Installing…"
                  : "Install " + h.name + " " + release}
              </button>
            </div>
          ) : (
            <button
              className="btn"
              disabled={busy || locked}
              onClick={() =>
                perform(async () => {
                  review(
                    await invoke<string>("agent_release", { provider: h.id }),
                  );
                })
              }
            >
              Review installation
            </button>
          )}
        </>
      );
    if (info.browser)
      return (
        <>
          <p>
            Use your existing {h.name} Agent login or sign in through your
            browser. Signing in updates the login shared with the CLI.
          </p>
          {pending === "login" ? (
            <>
              <p role="status">
                {code
                  ? "Check that the browser shows the same code."
                  : "Complete sign-in in your browser…"}
              </p>
              {code && <strong className="loginCode">{code}</strong>}
              <button
                className="btn"
                onClick={() =>
                  invoke("cancel_agent_login").catch((e) => fail(String(e)))
                }
              >
                Cancel sign-in
              </button>
            </>
          ) : (
            <button
              className="btn primary"
              disabled={busy}
              onClick={() => signIn(h.id)}
            >
              Sign in with {h.name}
            </button>
          )}
          <small>{h.notice}</small>
        </>
      );
    return (
      <>
        <p>
          To sign in or change accounts, run this command in Terminal. Then
          recheck agents here.
        </p>
        {info.loginCommand ? (
          <code>{info.loginCommand}</code>
        ) : (
          <small>Checking the login command…</small>
        )}
      </>
    );
  }
  return (
    <section className="agentSetup">
      <p>
        Cadence checks this Mac for coding agents. Set up any you want now, or
        come back later from the sidebar.
      </p>
      {error && (
        <p role="alert" className="red">
          {error}
        </p>
      )}
      {checking && <p role="status">Checking this Mac…</p>}
      {[true, false].map((detected) => {
        const group = rows.filter((row) => row.detected === detected);
        if (!group.length || (checking && !detected)) return null;
        return (
          <section key={String(detected)}>
            <h3>{detected ? "Detected on this Mac" : "Other agents"}</h3>
            {group.map(({ h, info, saved }) => {
              const open = expanded === h.id;
              return (
                <div className="setupRow" key={h.id}>
                  <div className="line">
                    <ProviderIcon provider={h.id} />
                    <div className="grow">
                      <div className="line">
                        <strong>{h.name}</strong>
                        {h.version && <small>{h.version}</small>}
                      </div>
                      <small>
                        {h.checking
                          ? "Verifying…"
                          : [
                              !h.version &&
                                (info?.terminal
                                  ? "CLI found · Cadence install needed"
                                  : "Not installed in Cadence"),
                              info &&
                                (h.version || saved) &&
                                accounts[info.account],
                            ]
                              .filter(Boolean)
                              .join(" · ")}
                      </small>
                    </div>
                    {h.version && saved && (
                      <IconCircleCheck
                        className="green"
                        aria-label="Installation and login detected"
                      />
                    )}
                    <button
                      className="btn"
                      aria-label={"Configure " + h.name}
                      aria-expanded={open}
                      disabled={busy || checking || !info}
                      onClick={() => configure(h.id)}
                    >
                      {open ? "Hide" : h.version && saved ? "Manage" : "Set up"}
                    </button>
                  </div>
                  {open && (
                    <div className="setupDetails">{details(h, info)}</div>
                  )}
                </div>
              );
            })}
          </section>
        );
      })}
      <small>
        Saved logins are checked locally. Account access is verified when you
        use an agent.
      </small>
      <div className="line">
        <button
          className="btn"
          disabled={busy || checking}
          onClick={() =>
            perform(async () => {
              await invoke("verify_providers");
              data.providers.forEach((h) => clearModelCatalog(h.id));
              rescan((v) => v + 1);
            })
          }
        >
          <IconRefresh /> Recheck agents
        </button>
        <button className="btn primary push" disabled={busy} onClick={close}>
          Continue
        </button>
      </div>
    </section>
  );
}
