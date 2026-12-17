import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  IconActivity,
  IconBrandClaude,
  IconBrandOpenai,
  IconChevronDown,
  IconChevronRight,
  IconUsersGroup,
} from "@tabler/icons-react";
import { active, type Task } from "./model";
import "./agentActivity.css";

type Agent = {
  name: string;
  model: string;
  events: string[];
  status: string;
  result: string;
};
type Report = { provider: "Claude" | "Codex"; agents: Agent[] };

function statusOf(task: Task, agent: Agent, lead: boolean) {
  if (lead) return task.status === "Finished" ? "Completed" : task.status;
  if (agent.status !== "Running" || active(task)) return agent.status;
  // A lost channel or a completed parent doesn't prove a child succeeded.
  return "Tracking ended";
}

function AgentRows({ task, report }: { task: Task; report: Report }) {
  const [expanded, select] = useState(report.agents.length === 1 ? 0 : -1);
  const Brand =
    report.provider === "Claude" ? IconBrandClaude : IconBrandOpenai;
  return (
    <>
      <div className="agentsHeading line">
        <Brand />
        <strong>{report.provider}</strong>
        <span className="push">
          {active(task) ? "Current turn" : "Last turn"}
        </span>
      </div>
      {report.agents.map((agent, index) => {
        const status = statusOf(task, agent, index === 0);
        const open = expanded === index;
        const state =
          status === "Running"
            ? "blue"
            : status === "Completed"
              ? "green"
              : ["Approval", "Failed", "Interrupted", "Detached"].includes(
                    status,
                  )
                ? "amber"
                : "";
        return (
          <div key={index} className="agentRow">
            <button
              aria-expanded={open}
              onClick={() => select(open ? -1 : index)}
            >
              <IconChevronRight />
              <div>
                <div className="line">
                  <strong className={open ? "agentTitle" : "clip"}>
                    {agent.name}
                  </strong>
                  <span className={"push " + state}>{status}</span>
                </div>
                {!open && (
                  <div className="clip">
                    {agent.result ||
                      agent.events.at(-1) ||
                      agent.model ||
                      "Waiting for activity"}
                  </div>
                )}
              </div>
            </button>
            {open && (
              <section aria-label={agent.name + " activity"}>
                {agent.model && <div className="agentModel">{agent.model}</div>}
                {agent.events.length > 0 && (
                  <ol>
                    {agent.events.map((line, i) => (
                      <li key={i}>{line}</li>
                    ))}
                  </ol>
                )}
                {agent.result && <p>{agent.result}</p>}
                {!agent.events.length && !agent.result && (
                  <p>
                    {status === "Running"
                      ? "Waiting for activity…"
                      : "No activity reported."}
                  </p>
                )}
              </section>
            )}
          </div>
        );
      })}
    </>
  );
}

export function AgentActivity({ task }: { task: Task }) {
  const [open, show] = useState(false);
  const [report, setReport] = useState<Report | null>(null);
  const [error, fail] = useState("");
  const dock = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!open) return;
    let ignore = false;
    invoke<Report | null>("agent_activity", { id: task.id })
      .then((next) => {
        if (ignore) return;
        setReport(next);
        fail(next ? "" : "No activity for this turn.");
      })
      .catch((e) => {
        if (!ignore) fail(String(e));
      });
    return () => {
      ignore = true;
    };
  }, [open, task.id, task.agent_revision]);
  useEffect(() => {
    if (!open) return;
    function outside(e: Event) {
      if (!dock.current?.contains(e.target as Node)) show(false);
    }
    function escape(e: KeyboardEvent) {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      show(false);
      button.current?.focus();
    }
    document.addEventListener("keydown", escape, true);
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("keydown", escape, true);
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open]);
  const group = task.agent_count > 1;
  return (
    <div ref={dock} className="agentDock">
      <button
        className="changes"
        ref={button}
        aria-expanded={open}
        aria-controls={open ? "agent-report" : undefined}
        aria-label={
          group
            ? `Agent activity, ${task.agent_count} agents`
            : "Agent activity"
        }
        onClick={() => show(!open)}
      >
        {group ? <IconUsersGroup /> : <IconActivity />}
        {group ? `${task.agent_count} agents` : "Activity"}
        <IconChevronDown />
      </button>
      {open && (
        <section
          className="agentPanel"
          id="agent-report"
          aria-label="Agent activity"
        >
          {error ? (
            <p role="alert">{error}</p>
          ) : report ? (
            <AgentRows task={task} report={report} />
          ) : (
            <p role="status">Loading activity…</p>
          )}
        </section>
      )}
    </div>
  );
}
