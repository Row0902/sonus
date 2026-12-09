<script lang="ts">
  import { models } from "../state.svelte";
  import type { ModelAvailability } from "../ipc";

  /** Label shown on the left badge of a row. */
  function badgeLabel(availability: ModelAvailability): string {
    switch (availability) {
      case "active":
        return "Activo · Streaming";
      case "installed":
        return "Instalado";
      case "available":
        return "Disponible en HF";
    }
  }

  /** Action label for a row, or null when the model is already active. */
  function actionLabel(availability: ModelAvailability, sizeMb: number): string | null {
    switch (availability) {
      case "active":
        return null;
      case "installed":
        return "Usar este modelo";
      case "available":
        return `Descargar (${sizeMb} MB)`;
    }
  }
</script>

<div>
  {#if models.usingPreview}
    <p class="hint-strip" id="datos-de-ejemplo">
      <span class="badge badge--preview">Vista previa</span>
      Estas entradas son de ejemplo hasta que exista el comando IPC de catálogo; ninguna está descargada.
    </p>
  {/if}

  {#if models.entries.length === 0}
    <p>Sin modelos instalados todavía.</p>
  {:else}
    <ul class="model-list" aria-label="Inventario de modelos">
      {#each models.entries as entry (entry.id)}
        <li class="model-row {entry.availability === 'active' ? 'model-row--active' : ''}">
          <div>
            <p class="model-name">
              <span class="badge badge--{entry.availability}">{badgeLabel(entry.availability)}</span>
              {entry.name} ({entry.quantization})
            </p>
            <p class="model-meta">
              {entry.repoId} · {entry.sizeMb} MB · {entry.traits.join(" · ")}
            </p>
          </div>

          {#if actionLabel(entry.availability, entry.sizeMb)}
            <button class="btn" type="button" disabled aria-describedby="acciones-pendientes">
              {actionLabel(entry.availability, entry.sizeMb)}
            </button>
          {:else}
            <button class="btn btn--primary" type="button" disabled aria-describedby="acciones-pendientes">
              Activo (Predeterminado)
            </button>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="metric-detail" id="acciones-pendientes">
      Las acciones de descarga y activación se conectan con el comando IPC de modelos.
    </p>
  {/if}
</div>
