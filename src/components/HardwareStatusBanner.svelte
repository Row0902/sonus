<script lang="ts">
  import { hardware } from "../state.svelte";

  const profile = $derived(hardware.profile);

  const inferenceSharePercent = $derived(
    profile ? Math.round((Math.max(1, Math.floor(profile.cpuPhysical / 2)) / profile.cpuPhysical) * 100) : 0,
  );
</script>

<section aria-labelledby="titulo-rendimiento">
  <h2 class="panel-title" id="titulo-rendimiento">Rendimiento local</h2>

  {#if profile}
    <div class="card-grid">
      <article class="metric-card">
        <div>
          <p class="metric-label">CPU</p>
          <p class="metric-value">{profile.cpuPhysical} núcleos · {profile.cpuLogical} hilos</p>
          <progress
            class="meter"
            aria-label="Núcleos para inferencia"
            max="100"
            value={inferenceSharePercent}
          ></progress>
          <p class="metric-detail">Inferencia: {inferenceSharePercent} %</p>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">RAM</p>
          <p class="metric-value">{profile.ramTotalMb} MB</p>
          <p class="metric-detail">En reposo: sin medir</p>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">GPU</p>
          <p class="metric-value">{profile.vramMb} MB VRAM</p>
          <p class="metric-detail">
            {profile.vramMb >= 2048 ? "Sobre el piso: fp16" : "Bajo el piso: int8"}
          </p>
        </div>
      </article>

      <article class="metric-card">
        <div>
          <p class="metric-label">Inferencia</p>
          <p class="metric-value">{profile.backend}</p>
          <p class="metric-detail">Latencia: sin medir</p>
        </div>
      </article>
    </div>
  {:else}
    <p>Detectando hardware…</p>
  {/if}
</section>
