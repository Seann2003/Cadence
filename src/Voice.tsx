import { Channel, invoke } from "@tauri-apps/api/core";
import { IconMicrophone, IconSquare, IconX } from "@tabler/icons-react";
import { useLayoutEffect, useRef, useState, type RefObject } from "react";

type VoiceEvent = {
  phase: "starting" | "recording" | "finishing" | "done" | "error";
  text: string;
};

export function useVoice(
  chat: string,
  editor: RefObject<HTMLTextAreaElement | null>,
  edit: (text: string) => void,
  fail: (msg: string) => void,
  busy: boolean,
) {
  const active = useRef<number | null>(null);
  const [voice, setVoice] = useState<VoiceEvent>();
  const recording = !!voice && voice.phase !== "error";
  function discard() {
    const id = active.current;
    active.current = null;
    if (id !== null)
      void invoke("finish_prompt", { id, discard: true }).catch(() => {});
  }
  useLayoutEffect(() => {
    setVoice(undefined);
    window.addEventListener("pagehide", discard);
    return () => {
      window.removeEventListener("pagehide", discard);
      discard();
    };
  }, [chat]);
  function cancel() {
    discard();
    setVoice(undefined);
    editor.current?.focus();
  }
  function start() {
    const el = editor.current;
    if (!el || active.current !== null) return;
    const id = crypto.getRandomValues(new Uint32Array(1))[0];
    const channel = new Channel<VoiceEvent>();
    active.current = id;
    fail("");
    el.focus();
    setVoice({ phase: "starting", text: "" });
    channel.onmessage = (event) => {
      if (active.current !== id || editor.current !== el) return;
      if (event.phase === "error" || event.phase === "done")
        active.current = null;
      if (event.phase !== "done") {
        setVoice(event);
        return;
      }
      setVoice(undefined);
      if (!event.text) return;
      if (
        el.value.length -
          (el.selectionEnd - el.selectionStart) +
          event.text.length >
        el.maxLength
      ) {
        fail(
          "Recording would exceed the prompt limit. Shorten your draft first.",
        );
        return;
      }
      el.setRangeText(event.text, el.selectionStart, el.selectionEnd, "end");
      edit(el.value);
      el.focus();
    };
    invoke("record_prompt", { id, channel }).catch((e) => {
      if (active.current === id) {
        active.current = null;
        setVoice({ phase: "error", text: String(e) });
      }
    });
  }
  function stop() {
    const id = active.current;
    if (id === null || !voice) return;
    setVoice({ ...voice, phase: "finishing" });
    invoke("finish_prompt", { id, discard: false }).catch((e) => {
      if (active.current === id) {
        cancel();
        fail(String(e));
      }
    });
  }
  const label = recording ? "Stop recording" : "Record prompt";
  return {
    recording,
    cancel,
    button: (
      <button
        type="button"
        className={"toolIcon" + (recording ? " red" : "")}
        title={label}
        aria-label={label}
        disabled={recording ? voice?.phase !== "recording" : busy}
        onMouseDown={(e) => e.preventDefault()}
        onClick={recording ? stop : start}
      >
        {recording ? <IconSquare fill="currentColor" /> : <IconMicrophone />}
      </button>
    ),
    preview: voice && (
      <div className="voicePreview line">
        {voice.phase === "error" ? (
          <>
            <span role="alert" className="grow">
              {voice.text}
            </span>
            <button
              className="accent"
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => {
                const el = editor.current;
                el?.focus();
                if (!el || document.activeElement !== el) return;
                fail("");
                invoke("dictate")
                  .then(() => setVoice(undefined))
                  .catch((e) => fail(String(e)));
              }}
            >
              Start macOS Dictation
            </button>
          </>
        ) : (
          <>
            <span className="voiceDot" />
            <span role="status" className="grow">
              {voice.phase === "starting"
                ? "Requesting microphone…"
                : voice.phase === "finishing"
                  ? "Finishing transcript…"
                  : voice.text || "Listening on this Mac…"}
            </span>
          </>
        )}
        <button
          className="ic"
          aria-label={
            recording ? "Discard recording" : "Dismiss recording error"
          }
          onClick={cancel}
        >
          <IconX />
        </button>
      </div>
    ),
  };
}
