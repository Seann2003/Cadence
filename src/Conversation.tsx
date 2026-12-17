import Markdown from "react-markdown";
import {
  IconBrandOpenai,
  IconChevronRight,
  IconTerminal2,
} from "@tabler/icons-react";
import { timeline, type Message } from "./model";

export function Conversation({ messages }: { messages: Message[] }) {
  const entries = timeline(messages);
  return entries.map((m, index) => {
    if (m.role === "user")
      return (
        <div className="prompt" key={m.id}>
          {m.body}
        </div>
      );
    if (m.role === "activity") {
      const commands = m.events.filter((event) =>
        event.startsWith("Command"),
      ).length;
      const changes = m.events.length - commands;
      const summary = [
        commands > 0 && commands + (commands === 1 ? " command" : " commands"),
        changes > 0 &&
          changes + (changes === 1 ? " file update" : " file updates"),
      ]
        .filter(Boolean)
        .join(" · ");
      return (
        <details className="worklog" key={m.id}>
          <summary>
            <IconTerminal2 />
            {summary}
            <IconChevronRight />
          </summary>
          {m.events.map((e, i) => (
            <p key={i}>{e}</p>
          ))}
        </details>
      );
    }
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
    return (
      <section key={m.id}>
        {entries[index - 1]?.role !== m.role && (
          <div className="line agent">
            <IconBrandOpenai />
            {m.role === "reviewer" ? "Codex · Independent review" : "Codex"}
          </div>
        )}
        <div className="message">
          <Markdown
            skipHtml
            components={{
              // Agent output never initiates a request or navigates the WebView.
              a: ({ children, href }) => <span title={href}>{children}</span>,
              img: ({ alt }) => <span>{alt || "Image omitted"}</span>,
            }}
          >
            {m.body}
          </Markdown>
        </div>
      </section>
    );
  });
}
