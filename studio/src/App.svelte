<script lang="ts">
  import Pad from "./lib/Pad.svelte";
  import type { Frame, Geometry, Recording } from "./lib/types";
  import { parseRecording } from "./lib/types";

  // Default: Magic Trackpad 1 as reported by the kernel, so the preview has
  // the right proportions before anything is loaded.
  const MT1: Geometry = {
    x: { min: -2909, max: 3167, resolution: 46 },
    y: { min: -2456, max: 2565, resolution: 45 },
    flip_y: false,
    size_hint_mm: [130, 110],
  };

  let recording = $state<Recording | null>(null);
  let index = $state(0);
  let playing = $state(false);
  let speed = $state(1);
  let error = $state<string | null>(null);

  const geometry = $derived(recording?.header.geometry ?? MT1);
  const frames = $derived(recording?.frames ?? []);
  const frame = $derived<Frame | null>(frames[index] ?? null);
  const t0 = $derived(frames[0]?.t_us ?? 0);
  const elapsed = $derived(frame ? (frame.t_us - t0) / 1e6 : 0);
  const duration = $derived(frames.length ? (frames[frames.length - 1].t_us - t0) / 1e6 : 0);

  const TRAIL_LEN = 24;
  const trails = $derived.by(() => {
    const m = new Map<number, { x: number; y: number }[]>();
    for (let i = Math.max(0, index - TRAIL_LEN); i <= index && i < frames.length; i++) {
      for (const c of frames[i].contacts) {
        let pts = m.get(c.id);
        if (!pts) m.set(c.id, (pts = []));
        pts.push({ x: c.x, y: c.y });
      }
    }
    // keep only trails of contacts still present
    const live = new Set(frame?.contacts.map((c) => c.id) ?? []);
    for (const id of [...m.keys()]) if (!live.has(id)) m.delete(id);
    return m;
  });

  async function load(file: File) {
    error = null;
    playing = false;
    try {
      recording = parseRecording(await file.text());
      index = 0;
    } catch (e) {
      recording = null;
      error = (e as Error).message;
    }
  }

  function onFile(e: Event) {
    const f = (e.currentTarget as HTMLInputElement).files?.[0];
    if (f) void load(f);
  }

  function onDrop(e: DragEvent) {
    e.preventDefault();
    const f = e.dataTransfer?.files?.[0];
    if (f) void load(f);
  }

  // Playback follows the recorded timestamps, not a fixed frame rate.
  $effect(() => {
    if (!playing || frames.length === 0) return;
    let raf = 0;
    const startWall = performance.now();
    const startT = frames[index].t_us;
    const tick = () => {
      const target = startT + (performance.now() - startWall) * 1000 * speed;
      let i = index;
      while (i + 1 < frames.length && frames[i + 1].t_us <= target) i++;
      index = i;
      if (i >= frames.length - 1) {
        playing = false;
        return;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });

  function togglePlay() {
    if (!playing && index >= frames.length - 1) index = 0;
    playing = !playing;
  }
</script>

<main ondragover={(e) => e.preventDefault()} ondrop={onDrop}>
  <header>
    <h1>silkpad studio</h1>
    <p class="muted">
      Preview only. Live data from <code>silkpadd</code> arrives in a later phase; for now open a
      recording made with <code>silkpadctl record</code>.
    </p>
  </header>

  <section class="controls" aria-label="Recording">
    <label class="file">
      Open recording
      <input type="file" accept=".jsonl,application/x-ndjson,application/json" onchange={onFile} />
    </label>
    {#if recording}
      <span class="muted">
        {recording.header.device.model ?? recording.header.device.name}
        {#if recording.header.note}· {recording.header.note}{/if}
        · {frames.length} frames
      </span>
    {/if}
  </section>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  <Pad {geometry} {frame} {trails} />

  {#if frames.length > 0}
    <section class="transport" aria-label="Playback">
      <button type="button" onclick={togglePlay} aria-pressed={playing}>
        {playing ? "Pause" : "Play"}
      </button>
      <label>
        <span class="sr-only">Position</span>
        <input
          type="range"
          min="0"
          max={frames.length - 1}
          bind:value={index}
          oninput={() => (playing = false)}
        />
      </label>
      <span class="time">{elapsed.toFixed(2)} / {duration.toFixed(2)} s</span>
      <label>
        Speed
        <select bind:value={speed}>
          <option value={0.1}>0.1×</option>
          <option value={0.25}>0.25×</option>
          <option value={0.5}>0.5×</option>
          <option value={1}>1×</option>
          <option value={2}>2×</option>
        </select>
      </label>
    </section>
  {/if}
</main>

<style>
  main {
    max-width: 960px;
    margin: 0 auto;
    padding: 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }
  h1 {
    margin: 0;
    font-size: 1.4rem;
  }
  .muted {
    color: var(--muted);
    margin: 0.25rem 0 0;
  }
  .controls,
  .transport {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex-wrap: wrap;
  }
  .transport label:has(input[type="range"]) {
    flex: 1;
  }
  .transport input[type="range"] {
    width: 100%;
  }
  .file input {
    margin-left: 0.5rem;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .error {
    color: #ff453a;
    margin: 0;
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
