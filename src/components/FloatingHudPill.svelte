<script lang="ts">
  import { dictation, level, transcript } from "../state.svelte";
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
  const isListening = $derived(dictation.state === "listening");
  const meterPercent = $derived(Math.round(Math.min(Math.max(level.rms, 0), 1) * 100));
  const partialText = $derived(transcript.text.trim());
</script>

<div class="hud-root" role="status" aria-live="polite" aria-atomic="true">
  <div class="hud-line">
    <p class="hud-state">{spoken}</p>
    {#if isListening}
      <span class="hud-level" aria-hidden="true">
        <span class="hud-level-fill" style:width="{meterPercent}%"></span>
      </span>
    {/if}
  </div>

  {#if partialText !== ""}
    <p class="hud-transcript {transcript.isFinal ? 'hud-transcript--final' : ''}">{partialText}</p>
  {/if}
</div>
