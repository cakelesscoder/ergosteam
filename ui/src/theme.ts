import { invoke } from "@tauri-apps/api/core";

/** Pywal look, as in Nexus/Deckify: ground + accent from the palette, panels lifted toward the
 *  text colour, and the wallpaper blurred underneath glass. Follows `wal` re-runs. */
interface Wal {
  wallpaper?: string;
  special: { background: string; foreground: string };
  colors: Record<string, string>;
  mtime: number;
}

const parse = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const hex = (c: number[]) => "#" + c.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, "0")).join("");
export const mix = (a: string, b: string, t: number) => {
  const x = parse(a), y = parse(b);
  return hex(x.map((v, i) => v + (y[i] - v) * t));
};
const lum = (h: string) => {
  const [r, g, b] = parse(h).map((v) => v / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

let lastMtime = -1;
let wallUrl: string | null = null;

function apply(w: Wal) {
  const bg = w.special.background.toLowerCase();
  const fg = w.special.foreground.toLowerCase();
  const accent = (w.colors.color4 ?? "#7c5cff").toLowerCase();
  const accent2 = (w.colors.color5 ?? accent).toLowerCase();
  const dark = lum(bg) < 0.5;
  const s = document.documentElement.style;
  s.setProperty("--bg", bg);
  s.setProperty("--fg", fg);
  s.setProperty("--muted", mix(fg, bg, 0.4));
  s.setProperty("--panel", mix(bg, fg, dark ? 0.1 : 0.0));
  s.setProperty("--raised", mix(bg, fg, dark ? 0.18 : 0.08));
  s.setProperty("--line", mix(bg, fg, dark ? 0.24 : 0.16));
  s.setProperty("--accent", accent);
  s.setProperty("--accent2", accent2);
  s.setProperty("--on-accent", lum(accent) > 0.55 ? mix(bg, "#000000", 0.4) : "#ffffff");
  s.setProperty("--accent-soft", mix(accent, bg, 0.7));
}

async function refresh() {
  try {
    const w = await invoke<Wal>("read_pywal");
    if (w.mtime === lastMtime) return;
    lastMtime = w.mtime;
    apply(w);
    if (w.wallpaper) {
      const bytes = await invoke<ArrayBuffer>("read_wallpaper", { path: w.wallpaper });
      if (wallUrl) URL.revokeObjectURL(wallUrl);
      wallUrl = URL.createObjectURL(new Blob([bytes]));
      document.documentElement.style.setProperty("--wall", `url("${wallUrl}")`);
    }
  } catch {
    /* no pywal: the CSS defaults stay */
  }
}

export function startTheme() {
  void refresh();
  setInterval(refresh, 4000);
}
