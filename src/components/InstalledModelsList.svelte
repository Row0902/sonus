<script lang="ts">
  import { models } from "../state.svelte";
  import type { ModelAvailability } from "../ipc";

  function badgeLabel(availability: ModelAvailability): string {
    switch (availability) {
      case "active":
        return "Activo";
      case "installed":
        return "Instalado";
      case "available":
        return "Disponible";
    }
  }

  function actionLabel(availability: ModelAvailability, sizeMb: number): string {
    switch (availability) {
      case "active":
        return "Predeterminado";
      case "installed":
        return "Usar";
      case "available":
        return `Descargar ${sizeMb} MB`;
    }
  }
</script>

<div>
  {#if models.usingPreview}
    <p class="metric-detail">
      <span class="badge badge--preview">Ejemplo</span>
      Inventario de muestra
    </p>
  {/if}

  {#if models.entries.length === 0}
    <p>Sin modelos instalados</p>
  {:else}
    <ul class="model-list" aria-label="Modelos">
      {#each models.entries as entry (entry.id)}
        <li class="model-row {entry.availability === 'active' ? 'model-row--active' : ''}">
          <div>
            <p class="model-name">
              <span class="badge badge--{entry.availability}">{badgeLabel(entry.availability)}</span>
              {entry.name}
            </p>
            <p class="model-meta">{entry.quantization} · {entry.sizeMb} MB · {entry.traits.join(" · ")}</p>
          </div>

          <button
            class={entry.availability === "active" ? "btn btn--primary" : "btn"}
            type="button"
            disabled
            aria-describedby="acciones-pendientes"
          >
            {actionLabel(entry.availability, entry.sizeMb)}
          </button>
        </li>
      {/each}
    </ul>
    <p class="metric-detail" id="acciones-pendientes">Acciones: pendientes de IPC</p>
  {/if}
</div>
