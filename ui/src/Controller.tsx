import type { ReactNode } from "react";
import type { Status } from "./App";

/** Live input as text: what's held, where the fingers are, stick and trigger levels.
 *  Click a pad or stick row to edit it. */
const LABEL: Record<string, string> = {
  a: "A", b: "B", x: "X", y: "Y", view: "View", menu: "Menu", steam: "Steam", qam: "…", lb: "LB", rb: "RB", lt: "LT", rt: "RT",
  ls: "LS click", rs: "RS click", up: "Up", down: "Down", left: "Left", right: "Right", lp1: "L4", lp2: "L5", rp1: "R4", rp2: "R5",
  lpad: "Left pad press", rpad: "Right pad press", ls_touch: "Thumb on LS", rs_touch: "Thumb on RS", lgrip: "Left grip", rgrip: "Right grip",
};

function Meter({ v, signed }: { v: number; signed?: boolean }) {
  const pct = Math.min(1, Math.abs(v)) * (signed ? 50 : 100);
  const left = signed ? (v < 0 ? 50 - pct : 50) : 0;
  return (
    <span className={"meter" + (signed ? " signed" : "")}>
      <span style={{ left: `${left}%`, width: `${pct}%` }} />
    </span>
  );
}

export function Controller({ status, selected, onSelect }: { status: Status | null; selected: string | null; onSelect: (id: string) => void }) {
  const ax = status?.axes ?? { lx: 0, ly: 0, rx: 0, ry: 0, lt: 0, rt: 0 };
  const held = (status?.down ?? []).filter((b) => !["ls_touch", "rs_touch", "lgrip", "rgrip"].includes(b));
  const row = (id: string, name: string, body: ReactNode) => (
    <div className={"live-row click" + (selected === id ? " sel" : "")} onClick={() => onSelect(id)}>
      <span className="name">{name}</span>
      {body}
    </div>
  );
  const pad = (i: number) => {
    const f = status?.pads?.[i];
    return f?.down ? <span className="mono">{`${(f.x * 100).toFixed(0).padStart(3)} , ${(f.y * 100).toFixed(0).padStart(3)}`}</span> : <span className="muted">—</span>;
  };
  return (
    <div className="live">
      <div className="live-held">
        <span className="group-title">Held</span>
        <div className="chips">
          {held.length ? held.map((b) => <button key={b} className="chip on" onClick={() => onSelect(b)}>{LABEL[b] ?? b}</button>) : <span className="muted">Nothing — press a button to edit it</span>}
        </div>
      </div>
      <div className="live-grid">
        {row("lpad", "Left pad", pad(0))}
        {row("rpad", "Right pad", pad(1))}
        {row("ls", "Left stick", <span className="pair"><Meter v={ax.lx} signed /><Meter v={ax.ly} signed /></span>)}
        {row("rs", "Right stick", <span className="pair"><Meter v={ax.rx} signed /><Meter v={ax.ry} signed /></span>)}
        {row("lt", "Left trigger", <Meter v={ax.lt} />)}
        {row("rt", "Right trigger", <Meter v={ax.rt} />)}
      </div>
      <div className="live-sense muted">
        {(["ls_touch", "rs_touch", "lgrip", "rgrip"] as const).map((s) => (
          <span key={s} className={status?.down.includes(s) ? "sense on" : "sense"}>{LABEL[s]}</span>
        ))}
      </div>
    </div>
  );
}
