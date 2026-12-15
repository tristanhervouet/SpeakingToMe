import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";

/** One effect, as flash.rs sends it: lines in physical screen pixels. */
interface FlashEvent {
  id: number;
  kind: "insert" | "old" | "new" | "caret";
  origin: [number, number];
  scale: number;
  lines: [number, number, number, number][];
}

/** How long each effect stays on the page (its animation is shorter). */
const LIFE = 1200;

/** The effect over the text just inserted (its own transparent, click-through window). */
export default function Flash() {
  const [flashes, setFlashes] = useState<FlashEvent[]>([]);
  // The window may have moved since an effect began: every line is placed
  // against the window's latest corner.
  const [frame, setFrame] = useState<{ origin: [number, number]; scale: number }>({ origin: [0, 0], scale: 1 });

  useEffect(() => {
    document.body.classList.add("flash-body");
    const un = listen<FlashEvent>("flash", (e) => {
      const f = e.payload;
      setFrame({ origin: f.origin, scale: f.scale });
      setFlashes((all) => [...all, f]);
      setTimeout(() => setFlashes((all) => all.filter((x) => x.id !== f.id)), LIFE);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const { origin, scale } = frame;
  return (
    <>
      {flashes.map((f) =>
        f.lines.map(([x, y, w, h], i) => (
          <div
            key={`${f.id}-${i}`}
            className={`flash-mark flash-${f.kind}`}
            style={{
              left: (x - origin[0]) / scale,
              top: (y - origin[1]) / scale,
              width: w / scale,
              height: h / scale,
              animationDelay: f.kind === "insert" || f.kind === "new" ? `${i * 25}ms` : undefined,
            }}
          />
        )),
      )}
    </>
  );
}
