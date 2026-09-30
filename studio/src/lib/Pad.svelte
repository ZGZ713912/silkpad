<script lang="ts">
  import type { Frame, Geometry } from "./types";
  import { sizeMm } from "./types";

  interface Props {
    geometry: Geometry;
    frame: Frame | null;
    /** recent centroids per contact id, for motion trails */
    trails?: Map<number, { x: number; y: number }[]>;
  }

  let { geometry, frame, trails = new Map() }: Props = $props();

  const size = $derived(sizeMm(geometry));
  // Contact ellipse axes are raw units; scale so a typical fingertip
  // (~300 units on Magic Trackpad 1) is drawn at roughly 12 mm.
  const ELLIPSE_MM_PER_UNIT = 0.04;

  const colors = ["#0a84ff", "#30d158", "#ff9f0a", "#ff375f", "#bf5af2", "#64d2ff"];
  const color = (slot: number) => colors[slot % colors.length];

  const summary = $derived(
    frame
      ? `${frame.contacts.length} finger${frame.contacts.length === 1 ? "" : "s"}` +
          (frame.button ? ", clicked" : "")
      : "no data",
  );
</script>

<figure class="pad-wrap">
  <svg
    class="pad"
    class:clicked={frame?.button}
    viewBox={`0 0 ${size.w} ${size.h}`}
    role="img"
    aria-label={`Touchpad preview: ${summary}`}
  >
    <rect x="0" y="0" width={size.w} height={size.h} rx="6" class="surface" />

    {#each [...trails] as [id, pts] (id)}
      {#if pts.length > 1}
        <polyline
          points={pts.map((p) => `${p.x},${p.y}`).join(" ")}
          class="trail"
        />
      {/if}
    {/each}

    {#if frame}
      {#each frame.contacts as c (c.id)}
        {@const rx = Math.max(c.major * ELLIPSE_MM_PER_UNIT, 3) / 2}
        {@const ry = Math.max(c.minor * ELLIPSE_MM_PER_UNIT, 3) / 2}
        <!-- orientation on MT1 spans -31..32 for roughly -90..90 degrees -->
        {@const deg = (c.orientation / 32) * 90}
        <g transform={`translate(${c.x} ${c.y}) rotate(${deg})`}>
          <ellipse {rx} {ry} fill={color(c.slot)} class="contact" />
        </g>
        <text x={c.x} y={c.y - ry - 1.5} class="label">#{c.id}</text>
      {/each}
    {/if}
  </svg>
  <figcaption>
    {size.w.toFixed(0)}×{size.h.toFixed(0)} mm · {summary}
  </figcaption>
</figure>

<style>
  .pad-wrap {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .pad {
    width: 100%;
    max-height: 70vh;
    transition: transform 60ms ease-out;
  }
  .pad.clicked {
    transform: scale(0.99);
  }
  .surface {
    fill: var(--pad);
    stroke: color-mix(in srgb, var(--fg) 15%, transparent);
    stroke-width: 0.4;
  }
  .contact {
    opacity: 0.75;
  }
  .trail {
    fill: none;
    stroke: var(--muted);
    stroke-width: 0.4;
    stroke-linecap: round;
    stroke-linejoin: round;
    opacity: 0.6;
  }
  .label {
    font-size: 3px;
    fill: var(--fg);
    text-anchor: middle;
  }
  figcaption {
    color: var(--muted);
    font-size: 0.85rem;
  }
</style>
