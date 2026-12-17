import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  IconArrowLeft,
  IconGitPullRequest,
  IconCircleDot,
  IconPlayerPlay,
} from "@tabler/icons-react";
import type { Entry } from "./Inbox";
import type { Confirm, Tab } from "./Repository";
import { Diff } from "./Diff";

type Item = {
  id: number;
  number: number;
  title: string;
  body?: string;
  name: string;
  state: string;
  user?: { login: string };
  head: { ref: string; sha: string };
  base: { ref: string };
  merged: boolean;
  draft: boolean;
  mergeable: boolean | null;
  head_sha: string;
  head_branch: string;
  status: string;
  conclusion: string;
  display_title: string;
  filename: string;
  patch?: string;
  additions: number;
  deletions: number;
  pull_request?: unknown;
  default_branch: string;
  updated_at: string;
  path?: string;
  line?: number;
  diff_hunk?: string;
  steps?: {
    number: number;
    name: string;
    status: string;
    conclusion?: string;
  }[];
};
type Query = Record<string, unknown>;
type Api = <T>(request: Query) => Promise<T>;
type Write = (label: string, request: Query, preview?: string) => void;
type Props = {
  entry?: Entry;
  repo: string;
  origin: string;
  tab: Tab;
  branch: string;
  version: number;
  busy: boolean;
  confirm: Confirm;
};

function Pages({
  page,
  move,
  more,
}: {
  page: number;
  move: (n: number) => void;
  more: boolean;
}) {
  if (page === 1 && !more) return null;
  return (
    <div className="line">
      <button
        className="btn"
        disabled={page === 1}
        onClick={() => move(page - 1)}
      >
        Previous
      </button>
      Page {page}
      <button className="btn" disabled={!more} onClick={() => move(page + 1)}>
        Next
      </button>
    </div>
  );
}

export function GitHub({
  entry,
  repo,
  origin,
  tab,
  branch,
  version,
  busy,
  confirm,
}: Props) {
  const pr = tab === "Pull requests",
    runs = tab === "Actions";
  const kind = pr ? "pulls" : runs ? "runs" : "issues";
  const [closed, close] = useState(false);
  const [page, move] = useState(1);
  const [list, load] = useState<Item[]>();
  const [selected, select] = useState<Item>();
  const [composing, compose] = useState(false);
  const [error, fail] = useState("");
  const [filter, search] = useState("");
  const api: Api = (request) =>
    invoke("github_request", { repo, origin, request, workspace: entry?.root });
  useEffect(() => {
    if (entry) return;
    let cancelled = false;
    load(undefined);
    fail("");
    api<Item[] | { workflow_runs: Item[] }>({
      kind,
      page,
      ...(!runs && { closed }),
    })
      .then((data) => {
        if (!cancelled) load(Array.isArray(data) ? data : data.workflow_runs);
      })
      .catch((e) => {
        if (!cancelled) fail(String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [version, kind, page, closed]);
  const write: Write = (label, request, preview = "") => {
    confirm(
      label,
      [
        origin,
        entry
          ? "#" + entry.number + " " + entry.title
          : selected &&
            (runs
              ? selected.name + " · run " + selected.id
              : "#" + selected.number + " " + selected.title),
        preview,
      ]
        .filter(Boolean)
        .join("\n"),
      async () => {
        const result = await api<Item | null>(request);
        compose(false);
        if (result?.number && !selected) select(result);
        else if (runs) select(undefined);
        return (
          label + " succeeded" + (result?.number ? " · #" + result.number : "")
        );
      },
    );
  };
  const back = () => {
    compose(false);
    select(undefined);
  };
  const matching = list?.filter(
    (row) =>
      !row.pull_request &&
      [
        row.title,
        row.name,
        row.number,
        row.user?.login,
        row.head_branch,
        row.display_title,
      ]
        .join(" ")
        .toLowerCase()
        .includes(filter.toLowerCase()),
  );
  if (entry && !composing)
    return (
      <Detail
        key={version}
        row={{ id: entry.number, number: entry.number }}
        pr={pr}
        runs={false}
        api={api}
        write={write}
        version={version}
        edit={(item) => {
          select(item);
          compose(true);
        }}
      />
    );
  if (selected || composing)
    return (
      <>
        <button className="btn" onClick={back}>
          <IconArrowLeft />
          {entry ? "Cancel edit" : tab}
        </button>
        {composing ? (
          <Compose
            api={api}
            pr={pr}
            branch={branch}
            current={selected}
            write={write}
          />
        ) : (
          selected && (
            <Detail
              key={selected.id + "/" + version}
              row={selected}
              pr={pr}
              runs={runs}
              api={api}
              write={write}
              version={version}
              edit={(item) => {
                select(item);
                compose(true);
              }}
            />
          )
        )}
      </>
    );
  return (
    <>
      <div className="line">
        {!runs && (
          <>
            {["Open", "Closed"].map((name, i) => (
              <button
                key={name}
                aria-pressed={closed === !!i}
                onClick={() => {
                  move(1);
                  close(!!i);
                }}
              >
                {name}
              </button>
            ))}
          </>
        )}
        <input
          className="grow"
          aria-label="Filter this page"
          placeholder="Filter this page…"
          value={filter}
          onChange={(e) => search(e.target.value)}
        />
        {!runs && (
          <button
            className="btn primary"
            disabled={busy}
            onClick={() => compose(true)}
          >
            {pr ? "New pull request" : "New issue"}
          </button>
        )}
      </div>
      {error ? (
        <p className="amber" role="alert">
          {error}
        </p>
      ) : !list ? (
        <p role="status">Loading {tab.toLowerCase()}…</p>
      ) : (
        <>
          {matching?.map((row) => (
            <button
              className="repoRow"
              key={row.id}
              onClick={() => select(row)}
            >
              {pr ? (
                <IconGitPullRequest />
              ) : runs ? (
                <IconPlayerPlay />
              ) : (
                <IconCircleDot />
              )}
              <span className="grow">
                <b>{runs ? row.display_title : row.title}</b>
                <small>
                  {runs
                    ? row.name + " · " + row.head_branch
                    : "#" + row.number + " · " + row.user?.login}{" "}
                  · {new Date(row.updated_at).toLocaleDateString()}
                </small>
              </span>
              <span className="muted">
                {runs
                  ? row.conclusion || row.status
                  : row.draft
                    ? "Draft"
                    : row.state}
              </span>
            </button>
          ))}
          {!matching?.length && (
            <p>No matching {tab.toLowerCase()} on this page.</p>
          )}
          <Pages page={page} move={move} more={list.length === 30} />
        </>
      )}
    </>
  );
}

function Compose({
  pr,
  branch,
  api,
  write,
  current,
}: {
  pr: boolean;
  branch: string;
  api: Api;
  write: Write;
  current?: Item;
}) {
  const [base, setBase] = useState("");
  const [head, setHead] = useState(branch);
  const [refs, setRefs] = useState<Item[]>([]);
  const [error, fail] = useState("");
  useEffect(() => {
    if (!pr) return;
    let stop = false;
    Promise.all([
      api<Item>({ kind: "repository" }),
      api<Item[]>({ kind: "branches", page: 1 }),
    ])
      .then(([repo, rows]) => {
        if (!stop) {
          setBase((v) => v || repo.default_branch);
          setRefs(rows);
        }
      })
      .catch((e) => {
        if (!stop) fail(String(e));
      });
    return () => {
      stop = true;
    };
  }, [pr]);
  const label = pr
    ? "create pull request"
    : current
      ? "save issue"
      : "create issue";
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        const form = new FormData(e.currentTarget);
        const title = String(form.get("title")).trim(),
          body = String(form.get("body")),
          draft = form.has("draft");
        write(
          label,
          {
            title,
            body,
            ...(pr
              ? { kind: "create_pull", base, head, draft }
              : current
                ? { kind: "edit_issue", number: current.number }
                : { kind: "create_issue" }),
          },
          [
            pr ? (draft ? "Draft · " : "") + head + " → " + base : "",
            title,
            body,
          ]
            .filter(Boolean)
            .join("\n"),
        );
      }}
    >
      {pr && (
        <>
          <p>
            Use branches already pushed to GitHub. The base receives your
            changes.
          </p>
          {error && <p className="amber">{error}</p>}
          <div className="line">
            <label className="grow">
              Head branch
              <input
                required
                list="remote-branches"
                value={head}
                onChange={(e) => setHead(e.target.value)}
              />
            </label>
            →
            <label className="grow">
              Base branch
              <input
                required
                list="remote-branches"
                value={base}
                onChange={(e) => setBase(e.target.value)}
              />
            </label>
          </div>
          <datalist id="remote-branches">
            {refs.map((r) => (
              <option key={r.name} value={r.name} />
            ))}
          </datalist>
          <label className="choice">
            <input type="checkbox" name="draft" />
            Create as draft
          </label>
        </>
      )}
      <label>
        Title
        <input
          name="title"
          required
          maxLength={256}
          defaultValue={current?.title}
        />
      </label>
      <label>
        Description
        <textarea
          name="body"
          rows={6}
          maxLength={64000}
          defaultValue={current?.body ?? ""}
        />
      </label>
      <button className="btn primary" disabled={pr && base === head}>
        Review {pr ? "pull request" : "issue"}
      </button>
    </form>
  );
}

function Detail({
  row,
  pr,
  runs,
  api,
  version,
  write,
  edit,
}: {
  row: Pick<Item, "id" | "number">;
  pr: boolean;
  runs: boolean;
  api: Api;
  version: number;
  write: Write;
  edit: (item: Item) => void;
}) {
  const [item, show] = useState<Item>();
  const [section, view] = useState(runs ? "jobs" : "comments");
  const [page, move] = useState(1);
  const [rows, load] = useState<Item[]>();
  const [error, fail] = useState("");
  const [body, input] = useState("");
  const [method, choose] = useState("squash");
  const number = runs ? row.id : row.number;
  useEffect(() => {
    let stop = false;
    load(undefined);
    fail("");
    async function fetchDetail() {
      const detail = runs
        ? await api<Item>({ kind: "run", number })
        : await api<Item>({ kind: pr ? "pull" : "issue", number });
      if (stop) return;
      show(detail);
      const result = await api<Item[] | { jobs: Item[]; check_runs: Item[] }>({
        kind: section,
        page,
        ...(section === "checks" ? { sha: detail.head.sha } : { number }),
      });
      if (!stop)
        load(Array.isArray(result) ? result : result.jobs || result.check_runs);
    }
    show(undefined);
    fetchDetail().catch((e) => {
      if (!stop) fail(String(e));
    });
    return () => {
      stop = true;
    };
  }, [version, section, number, page]);
  const tabs = pr ? ["comments", "files", "checks", "reviews", "inline"] : [];
  const sha = item?.head?.sha || "";
  return (
    <>
      {error && (
        <p role="alert" className="amber">
          {error}
        </p>
      )}
      {!item && !error && <p>Loading details…</p>}
      {item && (
        <>
          <h3>{runs ? item.display_title : "#" + number + " " + item.title}</h3>
          {runs ? (
            <div className="line wrap">
              <span>
                {item.name} · {item.head_branch} ·{" "}
                {item.conclusion || item.status}
              </span>
              {(item.status === "completed"
                ? item.conclusion === "success"
                  ? ["rerun"]
                  : ["rerun", "rerun-failed-jobs"]
                : ["cancel"]
              ).map((action) => (
                <button
                  key={action}
                  className="btn"
                  onClick={() =>
                    write(
                      action.replaceAll("-", " "),
                      { kind: "run_action", number, action },
                      item.head_sha,
                    )
                  }
                >
                  {action === "rerun"
                    ? "Rerun all jobs"
                    : action === "cancel"
                      ? "Cancel run"
                      : "Rerun failed jobs"}
                </button>
              ))}
            </div>
          ) : (
            <>
              <p>
                {item.merged ? "Merged" : item.draft ? "Draft" : item.state} ·{" "}
                {item.user?.login}{" "}
                {pr && (
                  <code>
                    {item.head.ref} → {item.base.ref} · {sha.slice(0, 10)}
                  </code>
                )}
              </p>
              <p className="gitText">{item.body || "No description"}</p>
              <div className="line wrap">
                {tabs.map((s) => (
                  <button
                    key={s}
                    aria-pressed={s === section}
                    onClick={() => {
                      view(s);
                      move(1);
                    }}
                  >
                    {s === "inline"
                      ? "Inline comments"
                      : s[0].toUpperCase() + s.slice(1)}
                  </button>
                ))}
              </div>
            </>
          )}
          {rows?.map((r, i) =>
            section === "files" ? (
              <details key={r.filename}>
                <summary>
                  {r.filename} · +{r.additions} −{r.deletions}
                </summary>
                {r.patch ? (
                  <Diff patch={r.patch} />
                ) : (
                  <p>GitHub omitted this patch.</p>
                )}
              </details>
            ) : (
              <div key={r.id || i} className="repoRow">
                <div>
                  <b>
                    {r.name || r.user?.login}{" "}
                    {r.conclusion || r.status || r.state}
                  </b>
                  {section === "inline" && (
                    <details>
                      <summary>
                        {r.path}
                        {r.line ? " · line " + r.line : " · outdated"}
                      </summary>
                      {r.diff_hunk && <Diff patch={r.diff_hunk} />}
                    </details>
                  )}
                  {r.body && <p className="gitText">{r.body}</p>}
                  {runs && r.steps?.length ? (
                    <details>
                      <summary>{r.steps.length} steps</summary>
                      {r.steps.map((step) => (
                        <p key={step.number}>
                          {step.number}. {step.name} ·{" "}
                          {step.conclusion || step.status}
                        </p>
                      ))}
                    </details>
                  ) : null}
                </div>
              </div>
            ),
          )}
          {!rows && !error && <p>Loading {section}…</p>}
          {rows?.length === 0 && <p>No {section} on this page.</p>}
          <Pages page={page} move={move} more={rows?.length === 30} />
          {section === "files" && (
            <small>
              GitHub may truncate large patches. Review the complete diff before
              merging.
            </small>
          )}
          {!runs && (
            <>
              <textarea
                aria-label="Comment or review"
                placeholder="Leave a comment or review…"
                value={body}
                rows={3}
                maxLength={64000}
                onChange={(e) => input(e.target.value)}
              />
              <div className="line wrap">
                <button
                  className="btn"
                  disabled={!body.trim()}
                  onClick={() =>
                    write(
                      "post comment",
                      { kind: "comment", number, body },
                      body,
                    )
                  }
                >
                  Comment
                </button>
                {!pr && (
                  <button className="btn" onClick={() => edit(item)}>
                    Edit issue
                  </button>
                )}
                {!item.merged && (
                  <button
                    className="btn"
                    onClick={() =>
                      write(item.state === "open" ? "close" : "reopen", {
                        kind: "state",
                        number,
                        open: item.state !== "open",
                      })
                    }
                  >
                    {item.state === "open" ? "Close" : "Reopen"}{" "}
                    {pr ? "PR" : "issue"}
                  </button>
                )}
                {pr && item.state === "open" && (
                  <>
                    {["APPROVE", "REQUEST_CHANGES"].map((event) => {
                      const label =
                        event === "APPROVE" ? "Approve" : "Request changes";
                      return (
                        <button
                          key={event}
                          className="btn"
                          disabled={event !== "APPROVE" && !body.trim()}
                          onClick={() =>
                            write(
                              label,
                              { kind: "review", event, number, sha, body },
                              sha + "\n" + body,
                            )
                          }
                        >
                          {label}
                        </button>
                      );
                    })}
                  </>
                )}
              </div>
              {pr && item.state === "open" && !item.draft && (
                <div className="line wrap">
                  <select
                    aria-label="Merge method"
                    value={method}
                    onChange={(e) => choose(e.target.value)}
                  >
                    <option value="squash">Squash</option>
                    <option value="merge">Merge commit</option>
                    <option value="rebase">Rebase</option>
                  </select>
                  <button
                    className="btn primary"
                    disabled={item.mergeable === false}
                    onClick={() =>
                      write(
                        "merge PR",
                        { kind: "merge", number, sha, method },
                        method +
                          " · " +
                          item.head.ref +
                          " → " +
                          item.base.ref +
                          "\n" +
                          sha,
                      )
                    }
                  >
                    Merge PR
                  </button>
                  {item.mergeable === false && (
                    <span className="amber">
                      Resolve conflicts before merging.
                    </span>
                  )}
                </div>
              )}
            </>
          )}
        </>
      )}
    </>
  );
}
