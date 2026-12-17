import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  IconGitPullRequest,
  IconCircleDot,
  IconRefresh,
  IconBrandGithub,
} from "@tabler/icons-react";
import { folder } from "./model";
import { Repository } from "./Repository";

export type Section = "Pull requests" | "Issues";
type Checkout = { repo: string; origin: string };
export type Source = Checkout & {
  root: string;
  number: number;
  title: string;
  pull: boolean;
};
export type Entry = Source & {
  back: () => void;
  start: () => void;
  changed: () => void;
};
type User = { login: string };
type Row = {
  number: number;
  title: string;
  updatedAt: string;
  state: string;
  author: User | null;
  assignees: { nodes: User[] };
  isDraft?: boolean;
  mergeable?: string;
  reviewDecision?: string;
  reviewRequests?: { nodes: { requestedReviewer: User | null }[] };
  commits?: {
    nodes: { commit: { statusCheckRollup: { state: string } | null } }[];
  };
};
type Page = {
  nodes: Row[];
  totalCount: number;
  pageInfo: { hasNextPage: boolean; endCursor: string };
};
type Data = { viewer: User; repository: { pullRequests: Page; issues: Page } };
type Group = Checkout & { data?: Data; error?: string; loading?: boolean };
type Feed = {
  groups: Group[];
  warnings: string[];
  at?: number;
  pending?: boolean;
  error?: string;
};
const empty: Feed = { groups: [], warnings: [] };
const interval = 5 * 60 * 1000;
const read = (
  workspace: string,
  repo: Checkout,
  closed: boolean,
  section?: Section,
  after?: string,
) =>
  invoke<Data>("github_request", {
    workspace,
    repo: repo.repo,
    origin: repo.origin,
    request: {
      kind: "inbox",
      closed,
      after,
      pulls: section !== "Issues",
      issues: section !== "Pull requests",
    },
  });

// Only keep data in this window. Discard late results after a project change or rescan.
function useFeed(root: string, closed: boolean, enabled: boolean) {
  const [revision, bump] = useState(0);
  const [state, update] = useState<{ root: string; feed: Feed }>({
    root: "",
    feed: empty,
  });
  const current = state.root === root ? state.feed : empty;
  const refresh = () => bump((v) => v + 1);
  const generation = useRef(0);
  const cache = useRef(new Map<string, Feed>());
  useEffect(() => {
    const id = ++generation.current;
    if (!enabled || !root) return;
    let active = true;
    const previous = cache.current.get(root) ?? empty;
    const save = (feed: Feed) => {
      if (!active) return;
      cache.current.set(root, feed);
      update({ root, feed });
    };
    const load = async () => {
      save({ ...previous, pending: true, error: undefined });
      try {
        const { repos, warnings } = await invoke<{
          repos: Checkout[];
          warnings: string[];
        }>("workspace_repositories", { root });
        if (!active) return;
        const groups: Group[] = repos.map((r) => ({
          ...r,
          loading: true,
          data: previous.groups.find(
            (g) => g.repo === r.repo && g.origin === r.origin,
          )?.data,
        }));
        const publish = (pending: boolean) =>
          save({
            groups: [...groups],
            warnings,
            pending,
            at: pending ? previous.at : Date.now(),
          });
        publish(true);
        let next = 0;
        const worker = async () => {
          while (active && next < groups.length) {
            const i = next++,
              group = groups[i];
            try {
              const data = await read(root, group, closed);
              groups[i] = { ...group, loading: false, data };
            } catch (e) {
              groups[i] = { ...group, loading: false, error: String(e) };
            }
            publish(true);
          }
        };
        await Promise.all(
          Array.from({ length: Math.min(3, groups.length) }, worker),
        );
        publish(false);
      } catch (e) {
        save({ ...previous, pending: false, error: String(e) });
      }
    };
    void load();
    return () => {
      active = false;
      if (generation.current === id) generation.current++;
    };
  }, [root, enabled, revision, closed]);
  useEffect(() => {
    if (!enabled || !root) return;
    const check = () => {
      const feed = cache.current.get(root);
      if (
        document.visibilityState === "visible" &&
        feed &&
        !feed.pending &&
        !feed.groups.some((g) => g.loading) &&
        Date.now() - (feed.at ?? 0) >= interval
      )
        refresh();
    };
    const timer = window.setInterval(check, interval);
    window.addEventListener("focus", check);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
    };
  }, [root, enabled]);
  async function more(group: Group, section: Section) {
    const id = generation.current;
    const key = section === "Issues" ? "issues" : "pullRequests";
    const data = group.data;
    if (!data) return;
    const page = data.repository[key];
    function patch(change: Partial<Group>) {
      const feed = cache.current.get(root);
      if (id !== generation.current || !feed) return;
      const next = {
        ...feed,
        groups: feed.groups.map((g) =>
          g.repo === group.repo ? { ...g, ...change } : g,
        ),
      };
      cache.current.set(root, next);
      update({ root, feed: next });
    }
    patch({ loading: true });
    try {
      const result = await read(
        root,
        group,
        closed,
        section,
        page.pageInfo.endCursor,
      );
      if (result.viewer.login !== data.viewer.login)
        throw Error("GitHub account changed. Refresh the workspace.");
      const extra = result.repository[key];
      const rows = new Map(
        [...page.nodes, ...extra.nodes].map((row) => [row.number, row]),
      );
      patch({
        loading: false,
        error: undefined,
        data: {
          ...data,
          repository: {
            ...data.repository,
            [key]: { ...extra, nodes: [...rows.values()] },
          },
        },
      });
    } catch (e) {
      patch({ loading: false, error: String(e) });
    }
  }
  return { feed: current, refresh, more };
}

export function useInbox(root: string, visible: boolean) {
  const [opened, enable] = useState(() => new Set<string>());
  const [closed, change] = useState(false);
  const [seen, mark] = useState<Record<string, string>>({});
  const active = visible || opened.has(root);
  useEffect(() => {
    if (visible) enable((old) => new Set(old).add(root));
    else change(false);
  }, [visible, root]);
  const open = useFeed(root, false, active);
  const past = useFeed(root, true, visible && closed);
  return {
    root,
    open,
    active,
    closed,
    change,
    seen,
    mark,
    ...(closed ? past : open),
  };
}
type Inbox = ReturnType<typeof useInbox>;
const sections: Section[] = ["Pull requests", "Issues"];
export function InboxButtons({
  inbox,
  show,
  busy,
}: {
  inbox: Inbox;
  show: (s: Section) => void;
  busy: boolean;
}) {
  const { groups, pending, at, error, warnings } = inbox.open.feed;
  const partial = !!error || groups.some((g) => g.error) || warnings.length > 0;
  return (
    <div className="inboxButtons">
      {sections.map((section) => {
        const pulls = section === "Pull requests";
        const Icon = pulls ? IconGitPullRequest : IconCircleDot;
        const count = groups.reduce(
          (n, g) =>
            n +
            (g.data?.repository[pulls ? "pullRequests" : "issues"].totalCount ??
              0),
          0,
        );
        return (
          <button
            key={section}
            aria-label={section}
            disabled={busy}
            onClick={() => show(section)}
            title={
              section +
              " in " +
              folder(inbox.root) +
              (partial ? " · Some repositories could not be loaded" : "")
            }
          >
            <Icon />
            {section}
            <span className={"push mono " + (partial ? "amber" : "muted")}>
              {!inbox.active
                ? ""
                : pending && !at
                  ? "…"
                  : partial && !groups.some((g) => g.data)
                    ? "!"
                    : String(count) + (partial ? "+" : "")}
            </span>
          </button>
        );
      })}
    </div>
  );
}

const label = (value: string) => value.toLowerCase().replaceAll("_", " ");
export function WorkspaceInbox({
  inbox,
  section,
  busy,
  perform,
  start,
}: {
  inbox: Inbox;
  section: Section;
  busy: boolean;
  perform: (f: () => Promise<void>) => Promise<void>;
  start: (entry: Source) => void;
}) {
  const { root, feed, closed, change, seen, mark } = inbox;
  const [filter, setFilter] = useState("All");
  const [query, search] = useState("");
  const [origin, choose] = useState("");
  const [selected, select] = useState<Source>();
  const pull = section === "Pull requests";
  const Icon = pull ? IconGitPullRequest : IconCircleDot;
  if (selected)
    return (
      <Repository
        repo={selected.repo}
        initial={section}
        busy={busy}
        perform={perform}
        entry={{
          ...selected,
          back: () => select(undefined),
          start: () => start(selected),
          changed: () => {
            inbox.open.refresh();
            if (closed) inbox.refresh();
          },
        }}
      />
    );
  const groups = feed.groups.filter((g) => !origin || g.origin === origin);
  const loading = feed.pending || (!feed.at && !feed.error);
  return (
    <div className="repository">
      <div className="line repoTitle">
        <IconBrandGithub />
        <b title={root} className="clip">
          {folder(root)}
        </b>
        <span>
          {feed.groups.length}{" "}
          {feed.groups.length === 1 ? "repository" : "repositories"}
        </span>
        <small className="push" role="status">
          {loading
            ? "Refreshing…"
            : feed.at
              ? "Updated " + new Date(feed.at).toLocaleTimeString()
              : ""}
        </small>
        <button
          disabled={loading}
          className="ic"
          title="Refresh workspace"
          aria-label="Refresh workspace"
          onClick={inbox.refresh}
        >
          <IconRefresh />
        </button>
      </div>
      <div className="line wrap repoTabs">
        {["Open", "Closed"].map((name, i) => (
          <button
            key={name}
            aria-pressed={closed === !!i}
            onClick={() => change(!!i)}
          >
            {name}
          </button>
        ))}
        <select
          aria-label="Inbox filter"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        >
          {[
            "All",
            "Assigned to me",
            ...(pull ? ["Review requested"] : []),
            "Authored by me",
            "Unread in Cadence",
          ].map((f) => (
            <option key={f}>{f}</option>
          ))}
        </select>
        <select
          aria-label="Repository filter"
          value={origin}
          onChange={(e) => choose(e.target.value)}
        >
          <option value="">All repositories</option>
          {feed.groups.map((g) => (
            <option key={g.origin}>{g.origin}</option>
          ))}
        </select>
        <input
          className="grow"
          aria-label="Search workspace"
          placeholder="Title, # or author"
          value={query}
          onChange={(e) => search(e.target.value)}
        />
      </div>
      <div className="repoBody">
        {feed.error && (
          <p role="alert" className="amber">
            {feed.error}
          </p>
        )}
        {feed.warnings.map((w) => (
          <p className="amber" key={w}>
            {w}
          </p>
        ))}
        {!loading && !feed.error && !feed.groups.length && (
          <p>
            No GitHub repositories found. Choose a folder containing checkouts
            with a github.com origin.
          </p>
        )}
        {origin && !groups.length && !loading && (
          <p>Repository no longer found. Choose All repositories.</p>
        )}
        {groups.map((group) => {
          const { data } = group;
          const page = data?.repository[pull ? "pullRequests" : "issues"];
          const me = data?.viewer.login;
          const id = (row: Row) =>
            group.origin.toLowerCase() + "#" + row.number;
          const unread = (row: Row) => seen[id(row)] !== row.updatedAt;
          const matches = page?.nodes.filter((row) => {
            if (
              filter === "Assigned to me" &&
              !row.assignees.nodes.some((u) => u.login === me)
            )
              return false;
            if (
              filter === "Review requested" &&
              !row.reviewRequests?.nodes.some(
                (r) => r.requestedReviewer?.login === me,
              )
            )
              return false;
            if (filter === "Authored by me" && row.author?.login !== me)
              return false;
            if (filter === "Unread in Cadence" && !unread(row)) return false;
            return [
              group.origin,
              row.title,
              "#" + row.number,
              row.author?.login,
            ]
              .join(" ")
              .toLowerCase()
              .includes(query.trim().toLowerCase());
          });
          return (
            <section key={group.origin} className="inboxGroup">
              <div className="line">
                <b title={group.repo}>{group.origin}</b>
                <span className="muted mono">{page?.totalCount}</span>
                {group.loading && <small>Loading…</small>}
              </div>
              {group.error && (
                <p className="amber" role="alert">
                  {data ? "Cached results · " : ""}
                  {group.error}
                </p>
              )}
              {matches?.map((row) => {
                const ci =
                  row.commits?.nodes[0]?.commit.statusCheckRollup?.state;
                return (
                  <button
                    key={row.number}
                    className="repoRow"
                    onClick={() => {
                      mark((old) => ({ ...old, [id(row)]: row.updatedAt }));
                      select({
                        root,
                        repo: group.repo,
                        origin: group.origin,
                        pull,
                        title: row.title,
                        number: row.number,
                      });
                    }}
                  >
                    <Icon className={unread(row) ? "accent" : "muted"} />
                    <span className="grow">
                      <b>{row.title}</b>
                      <small>
                        #{row.number} · {row.author?.login || "Deleted user"} ·{" "}
                        {new Date(row.updatedAt).toLocaleDateString()}
                        {unread(row) ? " · Unread" : ""}
                      </small>
                    </span>
                    <span className="inboxSignals">
                      {row.isDraft && <span>Draft</span>}
                      {row.state !== "OPEN" && <span>{label(row.state)}</span>}
                      {ci && (
                        <span
                          className={
                            ci === "SUCCESS"
                              ? "green"
                              : ["FAILURE", "ERROR"].includes(ci)
                                ? "red"
                                : "amber"
                          }
                        >
                          CI {label(ci)}
                        </span>
                      )}
                      {row.reviewDecision && (
                        <span>{label(row.reviewDecision)}</span>
                      )}
                      {row.mergeable === "CONFLICTING" && (
                        <span className="red">Conflicts</span>
                      )}
                    </span>
                  </button>
                );
              })}
              {page && !matches?.length && (
                <small>
                  {page.totalCount
                    ? "No matches in loaded items."
                    : "No " +
                      (closed ? "closed " : "open ") +
                      section.toLowerCase() +
                      "."}
                </small>
              )}
              {page?.pageInfo.hasNextPage && (
                <button
                  className="btn"
                  disabled={group.loading || feed.pending}
                  onClick={() => inbox.more(group, section)}
                >
                  Load more · {page.nodes.length} of {page.totalCount}
                </button>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}
