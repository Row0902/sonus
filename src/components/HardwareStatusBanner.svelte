<script lang="ts">
  import { dictation, hardware } from "../state.svelte";

  const profile = $derived(hardware.profile);

  const inferenceSharePercent = $derived.by(() => {
    const current = hardware.profile;
    if (!current || current.cpuPhysical === 0) {
      return 0;
    }
    // The domain budgets half the physical cores; the display states that share.
    return Math.round((Math.max(1, Math.floor(current.cpuPhysical / 2)) / current.cpuPhysical) * 100);
  });
</script>

<section id="hardware" tabindex="-1" aria-labelledby="titulo-rendimiento">
  <h2 class="panel-title" id="titulo-rendimiento">Rendimiento y Hardware Local</h2>

  {#if profile}
    <div class="card-grid">
      <article class="metric-card">
        <div>
          <p class="metric-label">Procesador</p>
          <p class="metric-value">{profile.cpuPhysical} núcleos físicos · {profile.cpuLogical} hilos</p>
          <p class="metric-detail">Presupuesto de inferencia: {inferenceSharePercent} % de los núcleos</p>
          <progress
            class="meter"
            aria-label="Núcleos asignados a la inferencia"
            max="100"
            value={inferenceSharePercent}
          ></progress>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">Memoria RAM</p>
          <p class="metric-value">{profile.ramTotalMb} MB instalados</p>
          <p class="metric-detail">Consumo en reposo: sin medir todavía</p>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">Gráficos</p>
          <p class="metric-value">{profile.gpuClass} · {profile.vramMb} MB VRAM</p>
          <p class="metric-detail">
            {#if profile.vramMb >= 2048}
              Cumple el piso de 2048 MB: puede usar fp16
            {:else}
              Bajo el piso de 2048 MB: la heurística elige int8
            {/if}
          </p>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">Inferencia</p>
          <p class="metric-value">Backend {profile.backend}</p>
          <p class="metric-detail">
            Estado: {dictation.message} · latencia sin medir · VAD no conectado
          </p>
        </div>
      </article>
    </div>
  {:else}
    <p>Detectando hardware…</p>
  {/if}
</section>
