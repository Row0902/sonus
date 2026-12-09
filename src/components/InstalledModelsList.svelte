<script lang="ts">
  import { activateModel, inventory, loaded } from "../state.svelte";
</script>

<div>
  <h3 class="field-label" id="instalados">Instalados</h3>

  {#if inventory.entries.length === 0}
    <p aria-labelledby="instalados">Sin modelos instalados</p>
  {:else}
    <ul class="model-list" aria-labelledby="instalados">
      {#each inventory.entries as entry (entry.repoId)}
        {@const isLoaded = loaded.repoId === entry.repoId}
        <li class="model-row {isLoaded ? 'model-row--active' : ''}">
          <div>
            <p class="model-name">
              <span class="badge {isLoaded ? 'badge--active' : 'badge--installed'}">
                {isLoaded ? "Activo" : "Instalado"}
              </span>
              {entry.repoId}
            </p>
            <p class="model-meta">
              {entry.sizeMb} MB · {entry.hasOnnx ? "ONNX" : "sin grafo ONNX"}
            </p>
          </div>

          <button
            class={isLoaded ? "btn btn--primary" : "btn"}
            type="button"
            disabled={isLoaded || !entry.hasOnnx}
            onclick={() => activateModel(entry.repoId)}
          >
            {isLoaded ? "Cargado" : "Activar"}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>
