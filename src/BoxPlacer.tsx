// Puts the small stats box where the player wants it: they drag it on a picture
// from one of their own recordings, since the overlay itself lets every click
// through and League's HUD is another size for everyone.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { videoUrl, type Recording } from "./recordings";

/** Where the box is, as a share (0-1) of the room it can move in. */
export type Spot = [number, number];
/** Bottom right, above the teammates' icons at League's own sizes. */
export const TEAM_SPOT: Spot = [1, 0.65];

/** As MARGIN in overlay_place.rs: the window keeps this far from the edges. */
const MARGIN = 10;

/** The largest scale at which a box this wide fits on the screen. */
export const boxRoom = (width: number) => Math.floor((screen.width - 2 * MARGIN) / width * 100) / 100;

const SAMPLES: Record<string, [string, string]> = {
  cs_min: ["7.2", "CS/min"], gold_min: ["412", "gold/min"], cs: ["164", "CS"], kda: ["5/2/7", "KDA"],
  kp: ["58%", "KP"], vision: ["18", "vision"], goal: ["2", "goal"],
};

const clamp = (v: number) => Math.min(1, Math.max(0, v));

/** A moment well into the game, when the HUD is complete. */
const moment = (r: Recording) => (r.offset_secs ?? 0) + Math.min(600, r.duration_secs / 2);

export function BoxPlacer({ stats, scale: wanted, start, recordings, onSave, onClose }: {
  stats: string[]; scale: number; start: Spot; recordings: Recording[]; onSave: (spot: Spot) => void; onClose: () => void;
}) {
  const [spot, setSpot] = useState(start);
  const [noPicture, setNoPicture] = useState(false);
  const picture = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  // The picture's size over the screen's, and the box' own size.
  const [size, setSize] = useState({ k: 0, w: 0, h: 0, scale: wanted });
  useLayoutEffect(() => {
    const measure = () => {
      if (!picture.current || !box.current) return;
      const { offsetWidth: w, offsetHeight: h } = box.current;
      const scale = Math.min(wanted, boxRoom(w));
      setSize({ k: picture.current.clientWidth / screen.width, w: w * scale, h: h * scale, scale });
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(picture.current!);
    ro.observe(box.current!);
    return () => ro.disconnect();
  }, [wanted]);
  const room = { x: Math.max(1, screen.width - size.w - 2 * MARGIN), y: Math.max(1, screen.height - size.h - 2 * MARGIN) };
  const move = (dx: number, dy: number) => setSpot(([x, y]) => [clamp(x + dx / room.x), clamp(y + dy / room.y)]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const step = e.shiftKey ? 20 : 4;
      const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
      if (by) { e.preventDefault(); move(by[0], by[1]); }
      else if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const rec = recordings.find(r => r.duration_secs > 120);
  const sketch = !rec || noPicture;
  return (
    <div className="placer" role="dialog" aria-label="Place the small stats box">
      <header className="placer-head">
        <div>
          <h2>Drag the box to where you want it</h2>
          <p>{sketch ? "A sketch of the game. With a recording you see your own screen here." : "The picture is from your latest recording. The arrow keys move the box a little at a time."}</p>
        </div>
        <div className="placer-actions">
          <button type="button" className="q-btn q-btn-secondary" onClick={() => setSpot(TEAM_SPOT)}>Above teammates</button>
          <button type="button" className="q-btn q-btn-secondary" onClick={onClose}>Cancel</button>
          <button type="button" className="q-btn q-btn-primary" onClick={() => onSave(spot)}>Save</button>
        </div>
      </header>
      <div className="placer-area">
        <div className="placer-picture" ref={picture} style={{ aspectRatio: `${screen.width} / ${screen.height}`, ["--ratio" as string]: screen.width / screen.height }}>
          {sketch ? (
            <div className="placer-sketch" aria-hidden="true">
              <span className="placer-team">{[0, 1, 2, 3].map(i => <i key={i} />)}</span>
              <span className="placer-map">minimap</span>
            </div>
          ) : (
            <video src={videoUrl(rec)} muted playsInline preload="auto" onError={() => setNoPicture(true)}
              onLoadedMetadata={(e) => { e.currentTarget.currentTime = moment(rec); }} />
          )}
          <div className="placer-box ov-card ov-mini" ref={box}
            style={{ transform: `translate(${(MARGIN + spot[0] * room.x) * size.k}px, ${(MARGIN + spot[1] * room.y) * size.k}px) scale(${size.scale * size.k})`, visibility: size.k ? undefined : "hidden" }}
            onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
            onPointerMove={(e) => { if (e.currentTarget.hasPointerCapture(e.pointerId)) move(e.movementX / size.k, e.movementY / size.k); }}>
            {stats.map(k => SAMPLES[k] && <span key={k}><b>{SAMPLES[k][0]}</b> {SAMPLES[k][1]}</span>)}
          </div>
        </div>
      </div>
    </div>
  );
}
