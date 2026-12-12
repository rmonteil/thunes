<script lang="ts" module>
  /** What will happen to the photo when the person's sheet is saved. */
  export type PhotoChange = { kind: "keep" } | { kind: "set"; dataUrl: string } | { kind: "remove" };

  /** Side of the square sent to the core (it shrinks it again to 256 px). */
  const OUTPUT = 512;
  const ACCEPT = [".jpg", ".jpeg", ".png", ".webp"];
  /** Largest file accepted (a phone photo weighs 3 to 8 MB). */
  const MAX_BYTES = 25 * 1024 * 1024;

  function readAsDataUrl(file: File): Promise<string> {
    return new Promise((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(String(r.result));
      r.onerror = () => reject(r.error);
      r.readAsDataURL(file);
    });
  }

  function loadImage(src: string): Promise<HTMLImageElement> {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("image"));
      img.src = src;
    });
  }
</script>

<script lang="ts">
  import { thisDevice } from "./platform";
  // Choose, frame, replace or remove a person's photo (avatar), on their sheet.
  // Nothing is written until the sheet is saved: the parent applies `change`.
  import { tick } from "svelte";
  import { initials, photos } from "./scope.svelte";
  import { dropzone } from "./drop.svelte";

  let {
    personId,
    name,
    color,
    change = $bindable({ kind: "keep" }),
  }: { personId: number | null; name: string; color: string; change: PhotoChange } = $props();

  const current = $derived(personId !== null ? photos.byId[personId] : undefined);
  /** What the avatar will look like once saved. */
  const shown = $derived(change.kind === "set" ? change.dataUrl : change.kind === "remove" ? undefined : current);

  let input = $state<HTMLInputElement>();
  let error = $state("");

  // ---- framing step: drag to move, slider or wheel to zoom
  const FRAME = 220;
  let crop = $state<{ img: HTMLImageElement; src: string; zoom: number; x: number; y: number } | null>(null);
  let frameEl = $state<HTMLDivElement>();
  const base = (img: HTMLImageElement) => FRAME / Math.min(img.naturalWidth, img.naturalHeight);
  const scaleOf = (c: NonNullable<typeof crop>) => base(c.img) * c.zoom;

  /** Keeps the frame fully covered by the picture. */
  function clamp(c: NonNullable<typeof crop>) {
    const s = scaleOf(c);
    c.x = Math.min(0, Math.max(FRAME - c.img.naturalWidth * s, c.x));
    c.y = Math.min(0, Math.max(FRAME - c.img.naturalHeight * s, c.y));
  }

  async function open(file: File | undefined) {
    error = "";
    if (!file) return;
    if (!ACCEPT.some((ext) => file.name.toLowerCase().endsWith(ext)) && !/^image\/(jpeg|png|webp)$/.test(file.type)) {
      error = "Choisis une photo JPEG, PNG ou WebP. Une photo d'iPhone (HEIC) s'exporte en JPEG depuis l'app Photos.";
      return;
    }
    if (file.size > MAX_BYTES) {
      error = "Cette photo est trop lourde (25 Mo maximum).";
      return;
    }
    try {
      const src = await readAsDataUrl(file);
      const img = await loadImage(src);
      if (!img.naturalWidth || !img.naturalHeight) throw new Error("empty");
      const s = base(img);
      crop = { img, src, zoom: 1, x: (FRAME - img.naturalWidth * s) / 2, y: (FRAME - img.naturalHeight * s) / 2 };
      await tick();
      frameEl?.focus();
    } catch {
      error = "Cette image n'a pas pu être lue. Essaie une autre photo (JPEG ou PNG).";
    }
  }

  function setZoom(z: number) {
    if (!crop) return;
    const old = scaleOf(crop);
    // zoom around the centre of the frame
    const cx = (FRAME / 2 - crop.x) / old;
    const cy = (FRAME / 2 - crop.y) / old;
    crop.zoom = Math.min(4, Math.max(1, z));
    const s = scaleOf(crop);
    crop.x = FRAME / 2 - cx * s;
    crop.y = FRAME / 2 - cy * s;
    clamp(crop);
  }

  let drag: { id: number; x: number; y: number } | null = null;
  function down(e: PointerEvent) {
    if (!crop || e.button !== 0) return;
    drag = { id: e.pointerId, x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function move(e: PointerEvent) {
    if (!crop || !drag || drag.id !== e.pointerId) return;
    crop.x += e.clientX - drag.x;
    crop.y += e.clientY - drag.y;
    drag.x = e.clientX;
    drag.y = e.clientY;
    clamp(crop);
  }
  const up = () => (drag = null);
  function wheel(e: WheelEvent) {
    if (!crop) return;
    e.preventDefault();
    setZoom(crop.zoom * (e.deltaY < 0 ? 1.1 : 1 / 1.1));
  }
  function key(e: KeyboardEvent) {
    if (!crop) return;
    const step = e.shiftKey ? 20 : 5;
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [step, 0], ArrowRight: [-step, 0], ArrowUp: [0, step], ArrowDown: [0, -step],
    };
    if (moves[e.key]) {
      crop.x += moves[e.key][0];
      crop.y += moves[e.key][1];
      clamp(crop);
    } else if (e.key === "+" || e.key === "=") setZoom(crop.zoom * 1.1);
    else if (e.key === "-") setZoom(crop.zoom / 1.1);
    else if (e.key === "Enter") confirm();
    else if (e.key === "Escape") crop = null;
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  function confirm() {
    if (!crop) return;
    const s = scaleOf(crop);
    const side = FRAME / s;
    const canvas = document.createElement("canvas");
    const out = Math.round(Math.min(OUTPUT, side));
    canvas.width = canvas.height = out;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.fillStyle = "#fff";
    ctx.fillRect(0, 0, out, out);
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(crop.img, -crop.x / s, -crop.y / s, side, side, 0, 0, out, out);
    change = { kind: "set", dataUrl: canvas.toDataURL("image/jpeg", 0.9) };
    crop = null;
  }

  function remove() {
    error = "";
    change = personId !== null && current ? { kind: "remove" } : { kind: "keep" };
  }
</script>

<div
  class="photo-picker"
  use:dropzone={{ accept: ACCEPT, label: "une photo", disabled: !!crop, onFiles: (f) => open(f[0]) }}
>
  {#if crop}
    <div class="cropper">
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="frame"
        bind:this={frameEl}
        tabindex="0"
        role="application"
        aria-label="Cadrage de la photo : glisse pour la déplacer, molette ou + et − pour zoomer, Entrée pour valider"
        style:width="{FRAME}px"
        style:height="{FRAME}px"
        onpointerdown={down}
        onpointermove={move}
        onpointerup={up}
        onpointercancel={up}
        onwheel={wheel}
        onkeydown={key}
      >
        <img
          src={crop.src}
          alt=""
          draggable="false"
          style:width="{crop.img.naturalWidth * scaleOf(crop)}px"
          style:height="{crop.img.naturalHeight * scaleOf(crop)}px"
          style:transform="translate({crop.x}px, {crop.y}px)"
        />
        <span class="mask" aria-hidden="true"></span>
      </div>
      <div class="crop-side">
        <p class="small">Glisse la photo pour centrer le visage dans le cercle.</p>
        <label class="zoom small">
          <span>Zoom</span>
          <input
            type="range"
            min="1"
            max="4"
            step="0.01"
            value={crop.zoom}
            oninput={(e) => setZoom(Number(e.currentTarget.value))}
            aria-label="Zoom"
          />
        </label>
        <div class="crop-actions">
          <button type="button" class="btn ghost" onclick={() => (crop = null)}>Annuler</button>
          <button type="button" class="btn primary" onclick={confirm}>Valider le cadrage</button>
        </div>
      </div>
    </div>
  {:else}
    <span class="preview" style:background={color} aria-hidden="true">
      {#if shown}<img src={shown} alt="" draggable="false" />{:else}{initials(name || "?")}{/if}
    </span>
    <div class="side">
      <span class="label">Photo <span class="muted">(facultative)</span></span>
      <div class="buttons">
        <button type="button" class="btn" onclick={() => input?.click()}>
          {shown ? "Changer la photo" : "Ajouter une photo"}
        </button>
        {#if shown}
          <button type="button" class="btn ghost danger" onclick={remove}>Retirer</button>
        {:else if change.kind === "remove"}
          <button type="button" class="btn ghost" onclick={() => (change = { kind: "keep" })}>Remettre la photo</button>
        {/if}
      </div>
      <span class="muted small">
        {#if change.kind === "set"}Nouvelle photo, enregistrée avec la fiche.
        {:else if change.kind === "remove"}La photo sera retirée à l'enregistrement : les initiales reviennent.
        {:else}Ou glisse une photo ici. Elle reste dans ton coffre chiffré, sur {thisDevice}.{/if}
      </span>
    </div>
  {/if}
  <input
    bind:this={input}
    type="file"
    accept="image/jpeg,image/png,image/webp"
    hidden
    onchange={(e) => {
      open(e.currentTarget.files?.[0]);
      e.currentTarget.value = "";
    }}
  />
</div>
{#if error}<p class="error small" role="alert">{error}</p>{/if}

<style>
  .photo-picker {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px;
    border: 1px dashed var(--border);
    border-radius: 10px;
    margin-bottom: 12px;
  }
  .preview {
    width: 64px;
    height: 64px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: #fff;
    font-weight: 650;
    font-size: 26px;
    overflow: hidden;
    flex-shrink: 0;
  }
  .preview img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .label {
    font-weight: 600;
  }
  .buttons,
  .crop-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .cropper {
    display: flex;
    gap: 16px;
    align-items: center;
    flex-wrap: wrap;
    width: 100%;
  }
  .frame {
    position: relative;
    overflow: hidden;
    border-radius: 8px;
    background: #000;
    cursor: grab;
    touch-action: none;
    flex-shrink: 0;
    outline-offset: 3px;
  }
  .frame:active {
    cursor: grabbing;
  }
  .frame img {
    position: absolute;
    top: 0;
    left: 0;
    max-width: none;
    transform-origin: 0 0;
    user-select: none;
    pointer-events: none;
  }
  /* Darkens what will be cut off around the round avatar. */
  .mask {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    box-shadow: 0 0 0 200px rgb(0 0 0 / 0.55);
    border: 2px solid rgb(255 255 255 / 0.85);
    pointer-events: none;
  }
  .crop-side {
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex: 1;
    min-width: min(180px, 100%);
  }
  .zoom {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .zoom input {
    flex: 1;
    accent-color: var(--accent);
  }
  .error {
    margin-top: -6px;
  }
</style>
