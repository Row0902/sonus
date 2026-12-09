<script lang="ts">
  import { behaviour, dictation, level } from "../state.svelte";

  let canvas: HTMLCanvasElement | undefined = $state();

  const isCapturing = $derived(dictation.state === "listening");

  $effect(() => {
    const element = canvas;
    const ratio = Math.min(Math.max(level.rms, 0), 1);
    if (element) {
      paintLevel(element, ratio);
    }
  });

  /** Paints the live level as symmetric bars; a silent input stays flat instead of animating. */
  function paintLevel(element: HTMLCanvasElement, ratio: number): void {
    const context = element.getContext("2d");
    if (!context) {
      return;
    }
    const pixelRatio = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(element.clientWidth * pixelRatio));
    const height = Math.max(1, Math.round(element.clientHeight * pixelRatio));
    if (element.width !== width || element.height !== height) {
      element.width = width;
      element.height = height;
    }

    context.clearRect(0, 0, width, height);
    const bars = 64;
    const step = width / bars;
    const barWidth = Math.max(1, step * 0.55);
    const middle = height / 2;
    // A fixed silhouette keeps the drawing stable; the live level scales it.
    const silhouette = (index: number): number =>
      0.25 + 0.75 * Math.abs(Math.sin(index * 1.7) * Math.cos(index * 0.31));

    context.fillStyle = ratio > 0.01 ? "#35e29b" : "#1c3a30";
    for (let index = 0; index < bars; index += 1) {
      const magnitude = ratio * silhouette(index);
      const barHeight = Math.max(barWidth, magnitude * height * 0.9);
      const x = index * step + (step - barWidth) / 2;
      context.fillRect(x, middle - barHeight / 2, barWidth, barHeight);
    }

    context.strokeStyle = "#1c3a30";
    context.lineWidth = 1;
    context.beginPath();
    context.moveTo(0, middle);
    context.lineTo(width, middle);
    context.stroke();
  }
</script>

<section class="panel" id="estado" tabindex="-1" aria-labelledby="titulo-consola">
  <h2 class="panel-title" id="titulo-consola">Consola de Captura y Audio</h2>

  <div class="capture-grid">
    <div class="waveform-frame">
      <canvas class="waveform-canvas" bind:this={canvas} aria-hidden="true"></canvas>
    </div>

    <div>
      <h3 class="capture-heading">
        {isCapturing ? "Escuchando" : "Escuchando en segundo plano"}
      </h3>
      <p class="capture-copy">
        Presiona <span class="keycap">Ctrl</span> + <span class="keycap">Shift</span> +
        <span class="keycap">Espacio</span> para dictar en cualquier ventana.
      </p>

      <div class="toggle-grid">
        <label class="toggle-row">
          <input type="checkbox" bind:checked={behaviour.restoreClipboard} />
          Restaurar portapapeles
        </label>
        <label class="toggle-row">
          <input type="checkbox" bind:checked={behaviour.autoEnter} />
          Enviar Enter automático
        </label>
        <label class="toggle-row">
          <input type="checkbox" bind:checked={behaviour.cueTones} />
          Pitidos de audio (Cue tones)
        </label>
        <label class="toggle-row">
          <input type="checkbox" bind:checked={behaviour.hideHudWhenIdle} />
          Ocultar HUD en reposo
        </label>
      </div>

      <p class="hint-strip">El texto transcrito se escribirá directamente donde esté tu cursor.</p>
    </div>
  </div>
</section>
