import { useEffect, useRef, useState } from "react";
import {
  IconArrowLeft,
  IconArrowRight,
  IconBrandGithub,
  IconCheck,
  IconFolder,
  IconFolderPlus,
  IconGitBranch,
  IconLink,
  IconSearch,
  IconSquareDashed,
} from "@tabler/icons-react";
import { folder } from "./model";

const sources = [
  {
    id: "local",
    name: "Local folder",
    detail: "Open an existing project on this Mac",
    icon: IconFolder,
  },
  {
    id: "new",
    name: "New project",
    detail: "Start with an empty repository on main",
    icon: IconGitBranch,
  },
  {
    id: "url",
    name: "Git URL",
    detail: "Clone over HTTPS or SSH",
    icon: IconLink,
  },
  {
    id: "github",
    name: "GitHub repository",
    detail: "Clone by owner and repository name",
    icon: IconBrandGithub,
  },
];
type Props = {
  projects: string[];
  current: string;
  busy: boolean;
  adding: boolean;
  choose: (repo: string) => void;
  add: (source: string, name: string, input: string) => void;
  toggle: () => void;
};
export function Projects({
  projects,
  current,
  busy,
  adding,
  choose,
  add,
  toggle,
}: Props) {
  const [source, setSource] = useState("");
  const [query, search] = useState("");
  const [name, rename] = useState<string | null>(null);
  const [input, edit] = useState("");
  const [cursor, move] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const detail = sources.find((s) => s.id === source);
  const clone = source !== "new";
  const suggested = clone
    ? input
        .trim()
        .replace(/\/+$/, "")
        .split("/")
        .at(-1)
        ?.replace(/\.git$/, "")
    : "";
  const rows = (
    adding
      ? sources.map((s) => ({
          ...s,
          shortcut: "",
          action: () =>
            s.id === "local" ? add(s.id, "", "") : setSource(s.id),
        }))
      : projects
          .map((path, i) => ({
            id: path,
            name: folder(path)!,
            detail: path,
            icon: IconFolder,
            shortcut: i < 9 ? "⌘ " + (i + 1) : "",
            action: () => choose(path),
          }))
          .concat([
            {
              id: "",
              name: "No project",
              detail: "Leave the current workspace",
              icon: IconSquareDashed,
              shortcut: "⌥ ⌘ N",
              action: () => choose(""),
            },
          ])
  ).filter((s) =>
    (s.name + " " + s.detail)
      .toLowerCase()
      .includes(query.trim().toLowerCase()),
  );
  useEffect(() => {
    list.current?.children[cursor]?.scrollIntoView({ block: "nearest" });
  }, [cursor]);
  if (detail)
    return (
      <form
        className="projects"
        onSubmit={(e) => {
          e.preventDefault();
          if (!busy) add(source, name ?? suggested ?? "", input);
        }}
      >
        <button
          type="button"
          disabled={busy}
          className="muted"
          onClick={() => {
            setSource("");
            rename(null);
            edit("");
          }}
        >
          <IconArrowLeft />
          Sources
        </button>
        {clone && (
          <label>
            {source === "github" ? "GitHub owner/repository" : "Remote Git URL"}
            <input
              className="form-control"
              autoFocus
              value={input}
              maxLength={2048}
              required
              placeholder={
                source === "github"
                  ? "owner/project"
                  : "https://host/owner/project.git"
              }
              onChange={(e) => edit(e.target.value)}
            />
          </label>
        )}
        <label>
          {clone ? "Local folder name" : "Project name"}
          <input
            autoFocus={!clone}
            className="form-control"
            required
            maxLength={128}
            value={name ?? suggested}
            placeholder="Project name"
            onChange={(e) => rename(e.target.value)}
          />
        </label>
        <p>
          {clone
            ? "Only clone trusted code. Git will contact the remote using your local credentials. Keep tokens out of URLs."
            : "Cadence will create a new folder and an empty first commit on main."}{" "}
          Choose its parent folder next.
        </p>
        <button className="btn primary" disabled={busy}>
          {busy
            ? clone
              ? "Cloning…"
              : "Creating…"
            : clone
              ? "Choose folder & clone"
              : "Choose folder & create"}
          <IconArrowRight />
        </button>
      </form>
    );
  return (
    <div className="projects">
      <div className="projectSearch line">
        <IconSearch />
        <input
          autoFocus
          role="combobox"
          aria-label={adding ? "Find a source" : "Find a project"}
          aria-expanded="true"
          aria-controls="project-options"
          aria-activedescendant={rows[cursor] ? "choice-" + cursor : undefined}
          placeholder={
            adding ? "Find a source…" : "Find a project by name or path…"
          }
          value={query}
          onChange={(e) => {
            search(e.target.value);
            move(0);
          }}
          onKeyDown={(e) => {
            if (busy || e.nativeEvent.isComposing) return;
            if (e.key === "Backspace" && !query && adding) {
              e.preventDefault();
              toggle();
            }
            if (!rows.length) return;
            if (e.key === "Enter") {
              e.preventDefault();
              rows[cursor]?.action();
            }
            if (["ArrowDown", "ArrowUp"].includes(e.key)) {
              e.preventDefault();
              move(
                (cursor + (e.key === "ArrowUp" ? -1 : 1) + rows.length) %
                  rows.length,
              );
            }
          }}
        />
      </div>
      <div
        className="projectRows"
        ref={list}
        id="project-options"
        role="listbox"
        aria-label={adding ? "Sources" : "Projects"}
      >
        {rows.map(({ id, name, detail, icon: Icon, action, shortcut }, i) => (
          <button
            key={id}
            id={"choice-" + i}
            role="option"
            aria-selected={cursor === i}
            className="item"
            disabled={busy}
            onMouseMove={() => move(i)}
            onClick={action}
          >
            <span
              className={
                "sourceIcon " + (!adding && id === current ? "accent" : "muted")
              }
            >
              <Icon />
            </span>
            <span className="grow">
              <span className="clip">{name}</span>
              <span className="clip caption" title={detail}>
                {detail}
              </span>
            </span>
            {!adding && id === current && (
              <span className="accent current">
                <IconCheck />
                Current
              </span>
            )}
            {shortcut && <kbd>{shortcut}</kbd>}
          </button>
        ))}
        {!rows.length && <p>No matches</p>}
      </div>
      <div className="line projectFooter">
        <button className="accent" disabled={busy} onClick={toggle}>
          {adding ? (
            <>
              <IconArrowLeft />
              Projects
            </>
          ) : (
            <>
              <IconFolderPlus />
              Add project
            </>
          )}
        </button>
        <span className="small push">↑ ↓ Navigate · Return to select</span>
      </div>
    </div>
  );
}
