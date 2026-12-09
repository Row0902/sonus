<script lang="ts">
  import { dictation, level } from "../state.svelte";
  import type { DictationState } from "../ipc";

  // Terminal states the reader must hear; the wording is fixed by CONTRACT.md §8.
  const ANNOUNCED: Readonly<Record<DictationState, string>> = {
    idle: "Sonus en espera",
    listening: "Sonus escuchando",
    transcribing: "Transcribiendo",
    inserted: "Texto insertado",
    error: "Sonus no pudo completar el dictado",
  };

  const spoken = $derived(ANNOUNCED[dictation.state]);
  const meterPercent = $derived(
    Math.round(Math.min(Math.max(level.rms, 0), 1) * 100),
  );
</script>

<div id="hud" class="hud-root" role="status" aria-live="polite" aria-atomic="true">
  <p class="hud-state">{spoken}</p>
  <div class="hud-meter" aria-hidden="true">
    <span class="hud-meter-fill" style:width="{meterPercent}%"></span>
  </div>
</div>
