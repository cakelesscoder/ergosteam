import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { Controller } from "./Controller";

export interface Status {
  connected: boolean;
  name: string;
  /** The connected controller has the light ergosteam can set (a Steam Controller). */
  led: boolean;
  battery: number;
  paused: boolean;
  mode: "desktop" | "xbox";
  calib: null | { running: true; progress: number } | { running: false; left: number | null; right: number | null };
  pause_reason: "manual" | "game" | "steam" | null;
  error: string | null;
  down: string[];
  axes: { lx: number; ly: number; rx: number; ry: number; lt: number; rt: number };
  pads: { down: boolean; x: number; y: number }[];
}

interface Pad { mode: string; sensitivity: number; accel: number; natural: boolean; smoothing: number; inertia: boolean; friction: number; haptics: number; haptic_step: number; tap: boolean; edge_motion: number; jitter: number }
interface Stick { mode: string; speed: number; deadzone: number }
interface Led { color: string; brightness: number }
interface Config {
  led?: Led;
  general: { pause_in_games: boolean; pause_in_steam: boolean; toggle: string[]; xbox: string[]; xbox_apps: string[]; trigger_threshold: number; click_haptics: number; pads_calibrated: boolean; sleep_minutes: number };
  pads: { left: Pad; right: Pad };
  sticks: { left: Stick; right: Stick };
  buttons: Record<string, string>;
}

const NAMES: Record<string, string> = {
  a: "A", b: "B", x: "X", y: "Y", view: "View", menu: "Menu", steam: "Steam", qam: "Quick access (…)",
  lb: "Left bumper", rb: "Right bumper", lt: "Left trigger", rt: "Right trigger", ls: "Left stick click", rs: "Right stick click",
  up: "D-pad up", down: "D-pad down", left: "D-pad left", right: "D-pad right",
  lp1: "L4 paddle", lp2: "L5 paddle", rp1: "R4 paddle", rp2: "R5 paddle", lpad: "Left pad press / tap", rpad: "Right pad press / tap",
  ls_touch: "Thumb on left stick", rs_touch: "Thumb on right stick", lgrip: "Left grip sensor", rgrip: "Right grip sensor",
};
const GROUPS: [string, string[]][] = [
  ["Face", ["a", "b", "x", "y"]],
  ["Shoulders", ["lb", "rb", "lt", "rt"]],
  ["Back paddles", ["lp1", "lp2", "rp1", "rp2"]],
  ["Pads & sticks", ["lpad", "rpad", "ls", "rs"]],
  ["D-pad", ["up", "down", "left", "right"]],
  ["System", ["view", "menu", "steam", "qam"]],
  ["Touch sensors", ["ls_touch", "rs_touch", "lgrip", "rgrip"]],
];
const NIRI = [
  "focus-column-left", "focus-column-right", "focus-workspace-up", "focus-workspace-down", "toggle-overview",
  "close-window", "maximize-column", "fullscreen-window", "switch-preset-column-width", "center-column",
  "move-column-left", "move-column-right", "screenshot", "focus-monitor-next",
];

/** Light presets: the LED mixes red, green, blue and white, so strong colours look best. */
const LED_COLORS: [string, string][] = [
  ["#ff0000", "Red"], ["#ff5a00", "Orange"], ["#ffc800", "Yellow"], ["#00ff00", "Green"], ["#00ffc8", "Teal"],
  ["#00a0ff", "Sky"], ["#0000ff", "Blue"], ["#8000ff", "Purple"], ["#ff00a0", "Pink"], ["#ffffff", "White"],
];

export function App() {
  const [cfg, setCfg] = useState<Config | null>(null);
  const [windows, setWindows] = useState(false);
  /** Windows: the service starts at sign-in (null = not known, or not Windows). */
  const [autostart, setAutostart] = useState<boolean | null>(null);
  useEffect(() => {
    invoke<string>("platform").then((p) => setWindows(p === "windows")).catch(() => {});
    invoke<boolean | null>("autostart", {}).then(setAutostart).catch(() => {});
  }, []);
  const [err, setErr] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [sel, setSel] = useState<string | null>("rpad");
  const [follow, setFollow] = useState(true);
  const [calOpen, setCalOpen] = useState(false);
  const [saved, setSaved] = useState<"idle" | "saving" | "saved">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const prevDown = useRef<string[]>([]);
  /** A change still waiting for its debounced save (written at once if the window closes). */
  const pending = useRef<Config | null>(null);

  useEffect(() => {
    const un = getCurrentWindow().onCloseRequested(async () => {
      if (pending.current) await invoke("save_config", { value: pending.current }).catch(() => {});
    });
    return () => void un.then((f) => f());
  }, []);

  useEffect(() => {
    invoke<Config>("get_config").then(setCfg).catch((e) => setErr(String(e)));
    const un = listen<string>("status", (e) => {
      const s = JSON.parse(e.payload) as Status | null;
      setStatus(s);
      if (s) {
        const fresh = s.down.filter((b) => !prevDown.current.includes(b));
        prevDown.current = s.down;
        if (fresh.length && followRef.current) setSel(fresh[fresh.length - 1]);
      }
    });
    return () => void un.then((f) => f());
  }, []);
  const followRef = useRef(follow);
  followRef.current = follow;

  const update = (fn: (c: Config) => void) => {
    if (!cfg) return;
    const next = structuredClone(cfg);
    fn(next);
    setCfg(next);
    setSaved("saving");
    pending.current = next;
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      pending.current = null;
      invoke("save_config", { value: next })
        .then(() => {
          setSaved("saved");
          // Apply now; without this the service notices the file within a couple of seconds.
          invoke("service_cmd", { cmd: "reload" }).catch(() => {});
        })
        .catch((e) => setErr(String(e)));
    }, 350);
  };

  return (
    <div className="app">
      <div className="wall" />
      <header className="bar glass">
        <div className="brand"><span className="dot" />ergosteam</div>
        <StatusPill status={status} />
        <div className="spacer" />
        {saved !== "idle" && <span className="muted">{saved === "saving" ? "Saving…" : "Saved · applied live"}</span>}
        {status && (
          <button
            className={status.mode === "xbox" ? "btn accent" : "btn"}
            title="Xbox mode: the controller becomes a virtual Xbox 360 pad (browsers, Wine, games); the mouse mapping is off"
            onClick={() => invoke("service_cmd", { cmd: status.mode === "xbox" ? "desktop" : "xbox" })}
          >
            {status.mode === "xbox" ? "Xbox mode" : "Desktop mode"}
          </button>
        )}
        {status ? (
          <button className={status.paused ? "btn accent" : "btn"} onClick={() => invoke("service_cmd", { cmd: status.paused ? "resume" : "pause" })}>
            {status.paused ? "Resume" : "Pause"}
          </button>
        ) : (
          <button className="btn accent" onClick={() => invoke("start_service").catch((e) => setErr(String(e)))}>Start service</button>
        )}
      </header>
      {(err || status?.error) && <div className="error glass">{err ?? status?.error}</div>}
      {cfg && status?.connected && !cfg.general.pads_calibrated && !calOpen && (
        <div className="notice glass">
          <span>Calibrate the trackpads so a resting thumb doesn't jitter the cursor.</span>
          <button className="btn accent" onClick={() => setCalOpen(true)}>Calibrate</button>
          <button className="btn" onClick={() => update((c) => void (c.general.pads_calibrated = true))}>Not now</button>
        </div>
      )}
      {calOpen && cfg && <Calibrate status={status} onClose={() => { setCalOpen(false); invoke("service_cmd", { cmd: "calibrate-cancel" }).catch(() => {}); }}
        onApply={(l, r) => { update((c) => { if (l != null) c.pads.left.jitter = l; if (r != null) c.pads.right.jitter = r; c.general.pads_calibrated = true; }); setCalOpen(false); }} />}
      <main>
        <section className="left">
          <div className="glass card stage">
            <Controller status={status} selected={sel} onSelect={setSel} />
            <label className="follow"><input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} /> Select a control by pressing it</label>
          </div>
          {cfg && sel && (
            <div className="glass card">
              <Detail id={sel} cfg={cfg} update={update} windows={windows} />
            </div>
          )}
        </section>
        <section className="right glass card">
          {cfg ? (
            <>
              <h2>Buttons</h2>
              {GROUPS.map(([g, ids]) => (
                <div key={g} className="group">
                  <div className="group-title">{g}</div>
                  {ids.map((id) => (
                    <div key={id} className={"row click" + (sel === id ? " sel" : "") + (status?.down.includes(id) ? " lit" : "")} onClick={() => setSel(id)}>
                      <span className="name">{NAMES[id]}</span>
                      <span className="val">{describe(cfg.buttons[id])}</span>
                    </div>
                  ))}
                </div>
              ))}
              <h2>Light</h2>
              <LedEditor led={cfg.led ?? { color: "", brightness: 50 }} set={(fn) => update((c) => { c.led ??= { color: "", brightness: 50 }; fn(c.led); })} windows={windows} unsupported={!!status?.connected && !status.led} />
              <h2>General</h2>
              {autostart != null && (
                <Toggle label="Start with Windows" value={autostart} onChange={(v) => invoke<boolean | null>("autostart", { on: v }).then(setAutostart).catch((e) => setErr(String(e)))} />
              )}
              <div className="row">
                <span className="name">Xbox mode while running</span>
                <input className="text" value={(cfg.general.xbox_apps ?? []).join(", ")} placeholder={windows ? "game.exe, other.exe" : "darner.exe, game.exe"} title={windows ? "Programs (outside Steam) that switch to Xbox mode while they run" : "Windows programs (Wine/Proton, outside Steam) that switch to Xbox mode while they run"}
                  onChange={(e) => update((c) => void (c.general.xbox_apps = e.target.value.split(",").map((s) => s.trim()).filter(Boolean)))} />
              </div>
              <Toggle label="Pause while a Steam game runs" value={cfg.general.pause_in_games} onChange={(v) => update((c) => void (c.general.pause_in_games = v))} />
              <Toggle label="Pause while Steam is focused" value={cfg.general.pause_in_steam ?? true} onChange={(v) => update((c) => void (c.general.pause_in_steam = v))} />
              <div className="row">
                <span className="name">Trackpad calibration</span>
                <button className="btn" onClick={() => setCalOpen(true)} disabled={!status?.connected}>Calibrate…</button>
              </div>
              <Slider label="Pad press clonk" min={0} max={1.5} step={0.05} value={cfg.general.click_haptics} fmt={(v) => (v ? `${Math.round(v * 100)}%` : "Off")} onChange={(v) => update((c) => void (c.general.click_haptics = v))} />
              <Slider label="Sleep after screens off" min={0} max={60} step={1} value={cfg.general.sleep_minutes ?? 10} fmt={(v) => (v ? `${v} min` : "Never")} onChange={(v) => update((c) => void (c.general.sleep_minutes = v))} />
              <Slider label="Trigger click point" min={0.05} max={0.95} step={0.05} value={cfg.general.trigger_threshold} fmt={(v) => `${Math.round(v * 100)}%`} onChange={(v) => update((c) => void (c.general.trigger_threshold = v))} />
              <div className="row">
                <span className="name">On/off chord</span>
                <span className="val">{cfg.general.toggle.map((b) => NAMES[b] ?? b).join(" + ")}</span>
              </div>
              <div className="row">
                <span className="name">Desktop / Xbox mode chord</span>
                <span className="val">{(cfg.general.xbox ?? []).map((b) => NAMES[b] ?? b).join(" + ") || "None"}</span>
              </div>
            </>
          ) : (
            <p className="muted">Loading…</p>
          )}
        </section>
      </main>
    </div>
  );
}

function StatusPill({ status }: { status: Status | null }) {
  if (!status) return <span className="pill off">Service not running</span>;
  if (!status.connected) return <span className="pill off">No controller</span>;
  const bat = status.battery >= 0 ? ` · ${status.battery}%` : "";
  if (status.mode === "xbox" && !status.paused) return <span className="pill ok">Xbox 360 pad{bat}</span>;
  if (status.paused) return <span className="pill warn">{status.pause_reason === "game" ? "Paused for a Steam game" : status.pause_reason === "steam" ? "Paused while Steam is focused" : "Paused"}{bat}</span>;
  return <span className="pill ok">{status.name}{bat}</span>;
}

function describe(a: string | undefined): string {
  if (!a || a === "none") return "—";
  const [k, ...r] = a.split(":");
  const v = r.join(":");
  // Half-entered actions ("key:", "click:") are normal while editing: never crash on them.
  const cap = (x: string) => x.charAt(0).toUpperCase() + x.slice(1);
  if (k === "click") return v ? `${cap(v)} click` : "Click (pick a button)";
  if (k === "key") return v.split("+").filter(Boolean).map(cap).join(" + ") || "Keys (none set)";
  if (k === "scroll") return `Scroll ${v}`;
  if (k === "toggle") return "Toggle ergosteam";
  if (k === "cmd") return v.startsWith("niri msg action ") ? `niri: ${v.slice(16)}` : v;
  return a;
}

/** Settings for whatever's selected: its button action, plus pad/stick behaviour. */
function Detail({ id, cfg, update, windows }: { id: string; cfg: Config; update: (fn: (c: Config) => void) => void; windows: boolean }) {
  const pad = id === "lpad" ? "left" : id === "rpad" ? "right" : null;
  const stick = id === "ls" ? "left" : id === "rs" ? "right" : null;
  return (
    <>
      <h2>{NAMES[id] ?? id}</h2>
      <ActionEditor value={cfg.buttons[id] ?? "none"} onChange={(v) => update((c) => void (c.buttons[id] = v))} windows={windows} />
      {pad && <PadEditor p={cfg.pads[pad]} set={(fn) => update((c) => fn(c.pads[pad]))} />}
      {stick && <StickEditor s={cfg.sticks[stick]} set={(fn) => update((c) => fn(c.sticks[stick]))} />}
    </>
  );
}

/** The light above the Steam button: the controller's own colour, the pywal accent, or one you pick; and how bright. */
function LedEditor({ led, set, windows, unsupported }: { led: Led; set: (fn: (l: Led) => void) => void; windows: boolean; unsupported: boolean }) {
  const c = led.color.trim().toLowerCase();
  const mode = !c ? "own" : c.startsWith("pywal") ? "pywal" : "custom";
  const hex = /^#[0-9a-f]{6}$/.test(c) ? c : "#ff5a00";
  // The typed colour is only saved once it's a whole one, so half-typed values don't reach the service.
  const [text, setText] = useState(led.color);
  useEffect(() => setText(led.color), [led.color]);
  const modes: [string, string][] = [["own", "Controller's own"], ...(windows && mode !== "pywal" ? [] : [["pywal", "Pywal accent"] as [string, string]]), ["custom", "Custom"]];
  return (
    <div className="led">
      <Seg value={mode} options={modes} onPick={(m) => set((l) => void (l.color = m === "own" ? "" : m === "pywal" ? "pywal" : hex))} />
      {mode === "own" && <p className="muted">The controller shows how it's connected: white on the puck, blue on Bluetooth, green on USB.</p>}
      {mode === "pywal" && <p className="muted"><span className="swatch on" style={{ background: "var(--accent)" }} /> Follows your pywal palette, brightened for the light, and changes when you run wal.</p>}
      {mode === "custom" && (
        <div className="swatches">
          {LED_COLORS.map(([v, name]) => (
            <button key={v} className={"swatch" + (c === v ? " on" : "")} style={{ background: v }} title={name} onClick={() => set((l) => void (l.color = v))} />
          ))}
          <input type="color" className="swatch pick" value={hex} title="Pick any colour" onChange={(e) => set((l) => void (l.color = e.target.value.toLowerCase()))} />
          <input className="text hex" value={text} placeholder="#ff5a00" spellCheck={false} onBlur={() => setText(led.color)}
            onChange={(e) => {
              const t = e.target.value.trim().toLowerCase();
              setText(t);
              const m = /^#?([0-9a-f]{6})$/.exec(t);
              if (m) set((l) => void (l.color = `#${m[1]}`));
            }} />
        </div>
      )}
      <Slider label="Brightness" min={0} max={100} step={5} value={led.brightness} fmt={(v) => (v ? `${v}%` : "Off")} onChange={(v) => set((l) => void (l.brightness = v))} />
      {unsupported ? <p className="muted">This controller's light can't be set.</p> : <p className="muted">While charging, the controller pulses its own colour instead.</p>}
    </div>
  );
}

function PadEditor({ p, set }: { p: Pad; set: (fn: (p: Pad) => void) => void }) {
  return (
    <div className="sub">
      <div className="group-title">Touch</div>
      <Seg value={p.mode} options={[["mouse", "Cursor"], ["scroll", "Scroll"], ["none", "Off"]]} onPick={(v) => set((x) => void (x.mode = v))} />
      <Slider label="Sensitivity" min={0.2} max={2.5} step={0.05} value={p.sensitivity} fmt={(v) => v.toFixed(2)} onChange={(v) => set((x) => void (x.sensitivity = v))} />
      {p.mode !== "none" && <Slider label="Resting deadzone" min={0} max={0.03} step={0.0005} value={p.jitter ?? 0.004} fmt={(v) => (v ? `${(v * 100).toFixed(2)}%` : "Off")} onChange={(v) => set((x) => void (x.jitter = v))} />}
      <Slider label="Smoothing" min={0} max={1} step={0.05} value={p.smoothing} fmt={(v) => (v ? `${Math.round(v * 100)}%` : "Raw")} onChange={(v) => set((x) => void (x.smoothing = v))} />
      {p.mode === "mouse" && <Slider label="Acceleration" min={0} max={2} step={0.05} value={p.accel} fmt={(v) => (v ? v.toFixed(2) : "Linear")} onChange={(v) => set((x) => void (x.accel = v))} />}
      {p.mode !== "none" && <Toggle label={p.mode === "mouse" ? "Trackball roll after a flick" : "Keep gliding after a flick"} value={p.inertia} onChange={(v) => set((x) => void (x.inertia = v))} />}
      {p.mode !== "none" && p.inertia && <Slider label="Slow-down" min={0.5} max={15} step={0.5} value={p.friction} fmt={(v) => v.toFixed(1)} onChange={(v) => set((x) => void (x.friction = v))} />}
      {p.mode === "scroll" && <Toggle label="Natural scrolling" value={p.natural} onChange={(v) => set((x) => void (x.natural = v))} />}
      {p.mode === "mouse" && <Slider label="Edge push while dragging" min={0} max={3} step={0.1} value={p.edge_motion ?? 1} fmt={(v) => (v ? `${v.toFixed(1)}×` : "Off")} onChange={(v) => set((x) => void (x.edge_motion = v))} />}
      <Toggle label="Tap to click" value={p.tap} onChange={(v) => set((x) => void (x.tap = v))} />
      <Slider label="Haptic ticks" min={0} max={1.5} step={0.05} value={p.haptics} fmt={(v) => (v ? `${Math.round(v * 100)}%` : "Off")} onChange={(v) => set((x) => void (x.haptics = v))} />
      {p.mode === "mouse" && p.haptics > 0 && <Slider label="Tick spacing" min={10} max={200} step={5} value={p.haptic_step} fmt={(v) => `${v} px`} onChange={(v) => set((x) => void (x.haptic_step = v))} />}
    </div>
  );
}

function StickEditor({ s, set }: { s: Stick; set: (fn: (s: Stick) => void) => void }) {
  return (
    <div className="sub">
      <div className="group-title">Stick</div>
      <Seg value={s.mode} options={[["scroll", "Scroll"], ["mouse", "Cursor"], ["arrows", "Arrow keys"], ["none", "Off"]]} onPick={(v) => set((x) => void (x.mode = v))} />
      {(s.mode === "scroll" || s.mode === "mouse") && <Slider label="Speed" min={0.2} max={3} step={0.05} value={s.speed} fmt={(v) => v.toFixed(2)} onChange={(v) => set((x) => void (x.speed = v))} />}
      <Slider label="Deadzone" min={0.02} max={0.5} step={0.01} value={s.deadzone} fmt={(v) => `${Math.round(v * 100)}%`} onChange={(v) => set((x) => void (x.deadzone = v))} />
    </div>
  );
}

const KIND: [string, string][] = [["none", "Nothing"], ["click", "Mouse click"], ["key", "Keys"], ["cmd", "Command"], ["scroll", "Scroll"], ["toggle", "Toggle ergosteam"]];

function ActionEditor({ value, onChange, windows }: { value: string; onChange: (v: string) => void; windows: boolean }) {
  const [kind, ...rest] = value.split(":");
  const arg = rest.join(":");
  const setKind = (k: string) => onChange({ none: "none", toggle: "toggle", click: "click:left", key: "key:", cmd: "cmd:", scroll: "scroll:down" }[k] ?? "none");
  return (
    <div className="action">
      <Seg value={kind} options={KIND} onPick={setKind} />
      {kind === "click" && <Seg value={arg} options={[["left", "Left"], ["right", "Right"], ["middle", "Middle"], ["back", "Back"], ["forward", "Forward"]]} onPick={(v) => onChange(`click:${v}`)} />}
      {kind === "scroll" && <Seg value={arg} options={[["up", "Up"], ["down", "Down"], ["left", "Left"], ["right", "Right"]]} onPick={(v) => onChange(`scroll:${v}`)} />}
      {kind === "key" && <KeyRecorder value={arg} onChange={(v) => onChange(`key:${v}`)} />}
      {kind === "cmd" && (
        <>
          <input className="text" value={arg} placeholder={windows ? "command, e.g. explorer.exe shell:Downloads" : "shell command, e.g. niri msg action toggle-overview"} onChange={(e) => onChange(`cmd:${e.target.value}`)} />
          {!windows && (
            <div className="chips">
              {NIRI.map((n) => (
                <button key={n} className={"chip" + (arg === `niri msg action ${n}` ? " on" : "")} onClick={() => onChange(`cmd:niri msg action ${n}`)}>{n}</button>
              ))}
            </div>
          )}
        </>
      )}
    </div>
  );
}

const CODE: Record<string, string> = {
  ControlLeft: "ctrl", ControlRight: "rightctrl", ShiftLeft: "shift", ShiftRight: "rightshift", AltLeft: "alt", AltRight: "altgr",
  MetaLeft: "super", MetaRight: "super", OSLeft: "super", OSRight: "super", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
  Escape: "esc", Enter: "enter", Space: "space", Tab: "tab", Backspace: "backspace", Delete: "delete", Insert: "insert",
  Home: "home", End: "end", PageUp: "pageup", PageDown: "pagedown", Minus: "-", Equal: "=", Comma: ",", Period: ".", Slash: "/",
  BracketLeft: "leftbrace", BracketRight: "rightbrace", Semicolon: "semicolon", Quote: "apostrophe", Backquote: "grave", Backslash: "backslash",
  AudioVolumeUp: "volup", AudioVolumeDown: "voldown", AudioVolumeMute: "mute", MediaPlayPause: "playpause", PrintScreen: "sysrq",
};
const MODS = ["ctrl", "rightctrl", "shift", "rightshift", "alt", "altgr", "super"];
const keyName = (code: string) => CODE[code] ?? (code.startsWith("Key") ? code.slice(3).toLowerCase() : code.startsWith("Digit") ? code.slice(5) : /^F\d+$/.test(code) ? code.toLowerCase() : null);

/** Click, then press a key combo on your keyboard; or type it (ctrl+shift+t). */
function KeyRecorder({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const [rec, setRecState] = useState(false);
  const held = useRef<string[]>([]);
  // Grab the keyboard while recording so niri's own shortcuts (Super+Enter…) are recorded, not run.
  const setRec = (on: boolean) => {
    setRecState(on);
    invoke("grab_keys", { on }).catch(() => {});
  };
  useEffect(() => () => void invoke("grab_keys", { on: false }).catch(() => {}), []);
  return (
    <div className="keyrec">
      <input className="text" value={value} placeholder="ctrl+shift+t" onChange={(e) => onChange(e.target.value.replace(/\s/g, ""))} />
      <button
        className={"btn" + (rec ? " accent" : "")}
        onClick={() => setRec(true)}
        onBlur={() => setRec(false)}
        onKeyDown={(e) => {
          if (!rec) return;
          e.preventDefault();
          const k = keyName(e.code);
          if (!k) return;
          if (!held.current.includes(k)) held.current.push(k);
          if (!MODS.includes(k)) {
            // Held modifiers, plus the event's own modifier state (WebKitGTK may not send a
            // keydown for Super, or names it OSLeft).
            const mods = held.current.filter((x) => MODS.includes(x));
            const st = (m: string) => e.getModifierState(m as Parameters<typeof e.getModifierState>[0]);
            for (const [on, name] of [[e.ctrlKey, "ctrl"], [e.shiftKey, "shift"], [e.altKey, "alt"], [e.metaKey || st("Meta") || st("OS") || st("Super") || st("Hyper"), "super"]] as [boolean, string][]) {
              if (on && !mods.some((x) => x === name || x === `right${name}` || (name === "alt" && x === "altgr"))) mods.push(name);
            }
            const order = (x: string) => ["ctrl", "rightctrl", "super", "alt", "altgr", "shift", "rightshift"].indexOf(x);
            const combo = [...mods.sort((a, b) => order(a) - order(b)), k];
            onChange(combo.join("+"));
            held.current = [];
            setRec(false);
          }
        }}
        onKeyUp={(e) => {
          const k = keyName(e.code);
          held.current = held.current.filter((x) => x !== k);
        }}
      >
        {rec ? "Press keys…" : "Record"}
      </button>
    </div>
  );
}

function Seg<T extends string>({ value, options, onPick }: { value: T | string; options: [T, string][]; onPick: (v: T) => void }) {
  return (
    <div className="seg">
      {options.map(([v, l]) => (
        <button key={v} className={value === v ? "on" : ""} onClick={() => onPick(v)}>{l}</button>
      ))}
    </div>
  );
}

function Slider({ label, min, max, step, value, fmt, onChange }: { label: string; min: number; max: number; step: number; value: number; fmt: (v: number) => string; onChange: (v: number) => void }) {
  return (
    <label className="slider">
      <span className="name">{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} style={{ ["--p" as string]: `${((value - min) / (max - min)) * 100}%` }} />
      <span className="val">{fmt(value)}</span>
    </label>
  );
}

function Toggle({ label, value, onChange }: { label: string; value: boolean; onChange: (v: boolean) => void }) {
  return (
    <label className="toggle">
      <span className="name">{label}</span>
      <button className={"switch" + (value ? " on" : "")} onClick={() => onChange(!value)} />
    </label>
  );
}

/** Rest a thumb on each pad and keep still: the service measures the wobble and suggests a deadzone per pad. */
function Calibrate({ status, onClose, onApply }: { status: Status | null; onClose: () => void; onApply: (l: number | null, r: number | null) => void }) {
  const c = status?.calib ?? null;
  const [started, setStarted] = useState(false);
  // Lead-in so both hands can get to the controller after clicking Start.
  const [count, setCount] = useState<number | null>(null);
  useEffect(() => {
    if (count == null) return;
    if (count === 0) {
      setCount(null);
      setStarted(true);
      invoke("service_cmd", { cmd: "calibrate" }).catch(() => {});
      return;
    }
    const t = setTimeout(() => setCount(count - 1), 1000);
    return () => clearTimeout(t);
  }, [count]);
  const start = () => { setStarted(false); setCount(5); };
  const ok = (v: number | null) => v != null && v >= 0;
  const fmt = (v: number | null) => (v == null ? "no touch seen, unchanged" : v < 0 ? "thumb moved, try again" : `${(v * 100).toFixed(2)}% of the pad`);
  const pads = status?.pads ?? [];
  return (
    <div className="modal-back">
      <div className="modal glass card">
        <h2>Calibrate trackpads</h2>
        {count != null ? (
          <>
            <p>Hands on the controller: rest a thumb on each trackpad and keep still.</p>
            <div className="countdown">{count}</div>
            <div className="actions"><button className="btn" onClick={() => { setCount(null); onClose(); }}>Cancel</button></div>
          </>
        ) : !started || !c ? (
          <>
            <p>Rest a thumb lightly on <b>each</b> trackpad, the way you hold it while not moving, and keep still. After Start you get 5 seconds to get your hands on the controller, then it measures for 4.</p>
            <p className="muted">Touching: left {pads[0]?.down ? "yes" : "no"} · right {pads[1]?.down ? "yes" : "no"}</p>
            <div className="actions">
              <button className="btn" onClick={onClose}>Cancel</button>
              <button className="btn accent" onClick={start} disabled={!status?.connected || (started && !c)}>{started ? "Starting…" : "Start"}</button>
            </div>
          </>
        ) : c.running ? (
          <>
            <p>Keep still…</p>
            <div className="progress"><div style={{ width: `${Math.round(c.progress * 100)}%` }} /></div>
          </>
        ) : (
          <>
            <p>Resting deadzone:</p>
            <div className="row"><span className="name">Left pad</span><span className="val">{fmt(c.left)}</span></div>
            <div className="row"><span className="name">Right pad</span><span className="val">{fmt(c.right)}</span></div>
            <div className="actions">
              <button className="btn" onClick={onClose}>Cancel</button>
              <button className="btn" onClick={start}>Again</button>
              <button className="btn accent" onClick={() => onApply(ok(c.left) ? c.left : null, ok(c.right) ? c.right : null)} disabled={!ok(c.left) && !ok(c.right)}>Apply</button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
