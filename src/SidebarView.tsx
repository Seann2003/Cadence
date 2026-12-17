import { useState } from "react";
import { IconCheck, IconFolders, IconPlus, IconTrash } from "@tabler/icons-react";
import { folder, type SidebarView } from "./model";

// Choose whether the sidebar lists every project or only some.
export function SidebarProjects({
  projects,
  view,
  save,
}: {
  projects: string[];
  view: SidebarView;
  save: (projects: string[] | null) => void;
}) {
  const [all, setAll] = useState(!view.projects);
  const [picked, pick] = useState(new Set(view.projects ?? projects));
  return (
    <form
      className="sidebarView"
      onSubmit={(e) => {
        e.preventDefault();
        save(all ? null : projects.filter((p) => picked.has(p)));
      }}
    >
      <label className="choice">
        <input type="radio" checked={all} onChange={() => setAll(true)} />
        All projects
      </label>
      <label className="choice">
        <input type="radio" checked={!all} onChange={() => setAll(false)} />
        Specific projects
      </label>
      <fieldset disabled={all}>
        {projects.map((path) => (
          <label key={path} className="choice" title={path}>
            <input
              type="checkbox"
              checked={picked.has(path)}
              onChange={(e) => {
                const next = new Set(picked);
                if (e.target.checked) next.add(path);
                else next.delete(path);
                pick(next);
              }}
            />
            <span className="clip">{folder(path)}</span>
            <span className="clip small muted">{path}</span>
          </label>
        ))}
      </fieldset>
      <p>Hidden projects keep running. Opening a new chat in one shows it again.</p>
      <button className="btn primary">Show in sidebar</button>
    </form>
  );
}

const withoutChat = (view: SidebarView, chat: string) =>
  view.groups.map((g) => ({ ...g, chats: g.chats.filter((c) => c !== chat) }));

// Put a chat in one of your own groups, a new group, or back under its project.
export function MoveToGroup({
  chat,
  view,
  save,
}: {
  chat: string;
  view: SidebarView;
  save: (view: SidebarView) => void;
}) {
  const [name, rename] = useState("");
  const current = view.groups.find((g) => g.chats.includes(chat));
  const into = (id: string) =>
    save({
      ...view,
      groups: withoutChat(view, chat).map((g) =>
        g.id === id ? { ...g, chats: [...g.chats, chat] } : g,
      ),
    });
  return (
    <div className="sidebarView">
      {view.groups.map((g) => (
        <button
          key={g.id}
          className="item"
          aria-pressed={g === current}
          onClick={() => into(g.id)}
        >
          <IconFolders />
          <span className="clip grow">{g.name}</span>
          {g === current && <IconCheck className="accent" />}
        </button>
      ))}
      {current && (
        <button
          className="item"
          onClick={() => save({ ...view, groups: withoutChat(view, chat) })}
        >
          Back to its project
        </button>
      )}
      <form
        className="line"
        onSubmit={(e) => {
          e.preventDefault();
          const trimmed = name.trim();
          if (!trimmed) return;
          save({
            ...view,
            groups: [
              ...withoutChat(view, chat),
              { id: crypto.randomUUID(), name: trimmed, chats: [chat] },
            ],
          });
        }}
      >
        <input
          className="form-control grow"
          placeholder="New group name"
          maxLength={60}
          value={name}
          onChange={(e) => rename(e.target.value)}
        />
        <button className="btn" disabled={!name.trim()}>
          <IconPlus />
          Create
        </button>
      </form>
    </div>
  );
}

export function EditGroup({
  group,
  view,
  save,
}: {
  group: string;
  view: SidebarView;
  save: (view: SidebarView) => void;
}) {
  const g = view.groups.find((g) => g.id === group);
  const [name, rename] = useState(g?.name ?? "");
  if (!g) return <p>This group no longer exists.</p>;
  return (
    <form
      className="sidebarView"
      onSubmit={(e) => {
        e.preventDefault();
        if (!name.trim()) return;
        save({
          ...view,
          groups: view.groups.map((x) =>
            x.id === group ? { ...x, name: name.trim() } : x,
          ),
        });
      }}
    >
      <label>
        Group name
        <input
          className="form-control"
          maxLength={60}
          value={name}
          onChange={(e) => rename(e.target.value)}
        />
      </label>
      <div className="line">
        <button className="btn primary" disabled={!name.trim()}>
          Save
        </button>
        <button
          type="button"
          className="btn push"
          onClick={() =>
            save({ ...view, groups: view.groups.filter((x) => x.id !== group) })
          }
        >
          <IconTrash />
          Delete group
        </button>
      </div>
      <p className="small">Deleting a group moves its chats back to their projects.</p>
    </form>
  );
}
