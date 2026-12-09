<script lang="ts">
  import { dictation, hardware } from "../state.svelte";

  const hardwareSummary = $derived.by(() => {
    const profile = hardware.profile;
    if (!profile) {
      return "Detectando hardware…";
    }
    const graphics =
      profile.vramMb > 0 ? `${profile.gpuClass} (${profile.vramMb} MB)` : profile.gpuClass;
    return (
      `${profile.cpuPhysical} núcleos físicos, ${profile.cpuLogical} lógicos, ` +
      `${profile.ramTotalMb} MB de RAM, GPU ${graphics}, backend ${profile.backend}`
    );
  });
</script>

<section id="estado" aria-labelledby="titulo-estado">
  <h2 id="titulo-estado">Estado del dictado</h2>
  <p role="status" aria-live="polite" aria-atomic="true">{dictation.message}</p>
  {#if dictation.state === "error"}
    <p role="alert" aria-live="assertive" aria-atomic="true">
      Sonus no pudo completar el dictado
    </p>
  {/if}
</section>

<section id="hardware" aria-labelledby="titulo-hardware">
  <h2 id="titulo-hardware">Hardware detectado</h2>
  <p>{hardwareSummary}</p>
</section>
