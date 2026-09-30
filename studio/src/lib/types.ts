// Mirrors silkpad-core types. Hand-written for now; will be generated from
// silkpad-proto in P2 so the two sides cannot drift.

export interface Contact {
  id: number;
  slot: number;
  /** millimetres from the top-left corner */
  x: number;
  y: number;
  major: number;
  minor: number;
  orientation: number;
}

export interface Frame {
  t_us: number;
  contacts: Contact[];
  button: boolean;
  resync?: boolean;
}

export interface AxisRange {
  min: number;
  max: number;
  resolution: number;
}

export interface Geometry {
  x: AxisRange;
  y: AxisRange;
  flip_y: boolean;
  size_hint_mm: [number, number];
}

export interface DeviceInfo {
  name: string;
  bus: number;
  vendor: number;
  product: number;
  model?: string | null;
  max_slots: number;
}

export interface Header {
  format: "silkpad-recording";
  version: number;
  device: DeviceInfo;
  geometry: Geometry;
  note?: string;
}

export interface Recording {
  header: Header;
  frames: Frame[];
}

function unitsPerMm(a: AxisRange, fallbackMm: number): number {
  return a.resolution > 0 ? a.resolution : (a.max - a.min) / Math.max(fallbackMm, 1);
}

export function sizeMm(g: Geometry): { w: number; h: number } {
  return {
    w: (g.x.max - g.x.min) / unitsPerMm(g.x, g.size_hint_mm[0]),
    h: (g.y.max - g.y.min) / unitsPerMm(g.y, g.size_hint_mm[1]),
  };
}

/** Parse a `silkpadctl record` JSON Lines file. */
export function parseRecording(text: string): Recording {
  const lines = text.split("\n").filter((l) => l.trim() !== "");
  if (lines.length === 0) throw new Error("empty recording");
  const header = JSON.parse(lines[0]) as Header;
  if (header.format !== "silkpad-recording") {
    throw new Error(`not a silkpad recording (format=${String(header.format)})`);
  }
  const frames = lines.slice(1).map((l, i) => {
    try {
      return JSON.parse(l) as Frame;
    } catch (e) {
      throw new Error(`line ${i + 2}: ${(e as Error).message}`);
    }
  });
  return { header, frames };
}
