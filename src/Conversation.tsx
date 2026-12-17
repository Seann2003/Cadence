import { memo, useState } from "react";
import Markdown from "react-markdown";
import {
  IconBrandClaude,
  IconBrandOpenai,
  IconChevronRight,
  IconTerminal2,
} from "@tabler/icons-react";
import { timeline, type Message } from "./model";

// Repeating snapshot updates must not parse the entire transcript again.
const Reply = memo(function Reply({ body }: { body: string }) {
  return (
    <div className="message">
      <Markdown
        skipHtml
        components={{
          // Agent output never initiates a request or navigates the WebView.
          a: ({ children, href }) => <span title={href}>{children}</span>,
          img: ({ alt }) => <span>{alt || "Image omitted"}</span>,
        }}
      >
        {body}
      </Markdown>
    </div>
  );
});

function Activity({ events }: { events: string[] }) {
  const [expanded, setExpanded] = useState(false);
  const commands = events.filter((event) => event.startsWith("Command")).length;
  const changes = events.filter((event) =>
    event.startsWith("File update"),
  ).length;
  const other = events.length - commands - changes;
  const summary = [
    commands > 0 && commands + (commands === 1 ? " command" : " commands"),
    changes > 0 && changes + (changes === 1 ? " file update" : " file updates"),
    other > 0 && other + (other === 1 ? " activity" : " activities"),
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <details
      className="worklog"
      onToggle={(event) => setExpanded(event.currentTarget.open)}
    >
      <summary>
        <IconTerminal2 />
        {summary}
        <IconChevronRight />
      </summary>
      {expanded && events.map((e, i) => <p key={i}>{e}</p>)}
    </details>
  );
}

export const Conversation = memo(function Conversation({
  messages,
}: {
  messages: Message[];
}) {
  const entries = timeline(messages);
  return entries.map((m, index) => {
    if (m.role === "user")
      return (
        <div className="prompt" key={m.id}>
          {m.body}
        </div>
      );
    if (m.role === "activity") return <Activity key={m.id} events={m.events} />;
    if (m.role === "receipt")
      return (
        <p key={m.id} className="receipt">
          {m.body}
        </p>
      );
    if (m.role === "system")
      return (
        <p className="log amber" key={m.id}>
          {m.body}
        </p>
      );
    const claude = m.role === "claude" || m.role === "claude_reviewer";
    const review = m.role === "reviewer" || m.role === "claude_reviewer";
    return (
      <section key={m.id}>
        {entries[index - 1]?.role !== m.role && (
          <div className="line agent">
            {claude ? <IconBrandClaude /> : <IconBrandOpenai />}
            {claude ? "Claude" : "Codex"}
            {review ? " · Independent review" : ""}
          </div>
        )}
        <Reply body={m.body} />
      </section>
    );
  });
});
