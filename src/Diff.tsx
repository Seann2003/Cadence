import { memo, useLayoutEffect, useMemo, useRef, useState } from "react";

// Keep the full patch for review and Apply. Only mount the rows around the viewport.
const lineHeight = 23;
const overscan = 12;
const selectionMargin = 512;

export const Diff = memo(function Diff({ patch }: { patch: string }) {
  const viewport = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ from: 0, to: 0 });
  const { lines, columns } = useMemo(() => {
    const lines = patch.split("\n");
    // Reserve horizontal scroll space even when the longest row is offscreen.
    let columns = 0;
    for (const line of lines) {
      let width = line.length;
      if (line.includes("\t")) {
        width = 0;
        for (const c of line) width += c === "\t" ? 4 - (width % 4) : 1;
      }
      columns = Math.max(width, columns);
    }
    return { lines, columns };
  }, [patch]);

  useLayoutEffect(() => {
    const element = viewport.current!;
    function update() {
      // WebKit reports negative or out-of-range offsets during rubber banding.
      const top = Math.max(
        0,
        Math.min(
          element.scrollTop,
          element.scrollHeight - element.clientHeight,
        ),
      );
      let from = Math.max(0, Math.floor(top / lineHeight) - overscan);
      let to = Math.ceil((top + element.clientHeight) / lineHeight) + overscan;
      // Keep nearby text selections intact. A jump with text selected must
      // never pin the whole patch in the DOM.
      const selection = window.getSelection();
      const node = selection?.anchorNode;
      const anchor = node instanceof Element ? node : node?.parentElement;
      if (anchor && !selection?.isCollapsed && element.contains(anchor)) {
        const index = Number(
          anchor.closest<HTMLElement>("[data-row]")?.dataset.row,
        );
        if (index >= from - selectionMargin && index < to + selectionMargin) {
          from = Math.min(from, index);
          to = Math.max(to, index + 1);
        }
      }
      setRange((old) =>
        from === old.from && to === old.to ? old : { from, to },
      );
    }
    const resize = new ResizeObserver(update);
    resize.observe(element);
    element.addEventListener("scroll", update, { passive: true });
    update();
    return () => {
      resize.disconnect();
      element.removeEventListener("scroll", update);
    };
  }, [patch]);

  return (
    <div
      className="code"
      ref={viewport}
      role="region"
      aria-label="Unified diff"
      tabIndex={0}
    >
      {patch ? (
        <div
          className="lines"
          style={{
            height: lines.length * lineHeight + 12,
            paddingTop: range.from * lineHeight,
            minWidth: `max(100%, calc(${columns}ch + 20px))`,
            font: "14px var(--code)",
            tabSize: 4,
          }}
        >
          {lines.slice(range.from, range.to).map((line, i) => {
            const row = range.from + i;
            const kind = line.startsWith("+")
              ? "newline"
              : line.startsWith("-")
                ? "removed"
                : line.startsWith("@@")
                  ? "hunk"
                  : "";
            return (
              <div
                key={row}
                data-row={row}
                className={"ln " + kind}
                style={{
                  height: lineHeight,
                  lineHeight: lineHeight + "px",
                  paddingBlock: 0,
                }}
              >
                {line || " "}
              </div>
            );
          })}
        </div>
      ) : (
        <p className="hint">No pending changes for this target.</p>
      )}
    </div>
  );
});
