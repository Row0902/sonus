<script lang="ts">
  import {
    downloadRepository,
    downloads,
    inspectRepository,
    inspection,
  } from "../state.svelte";
  import InstalledModelsList from "./InstalledModelsList.svelte";

  let repo = $state("istupakov/parakeet-tdt-0.6b-v2-onnx");

  const megabytes = $derived(
    inspection.value ? Math.round(inspection.value.downloadBytes / (1024 * 1024)) : 0,
  );

  function percentOf(bytesDone: number, bytesTotal: number): number {
    return bytesTotal <= 0 ? 0 : Math.min(100, Math.round((bytesDone / bytesTotal) * 100));
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (repo.trim() !== "") {
      void inspectRepository(repo.trim());
    }
  }
</script>

<section class="panel" aria-labelledby="titulo-modelos">
  <h2 class="panel-title" id="titulo-modelos">Hugging Face</h2>

  <form class="repo-form" onsubmit={submit}>
    <label class="sr-only" for="repo-id">Repositorio</label>
    <input
      id="repo-id"
      class="repo-input"
      name="repo-id"
      type="text"
      bind:value={repo}
      placeholder="owner/repo"
      autocomplete="off"
      spellcheck="false"
    />
    <button class="btn btn--primary" type="submit" disabled={inspection.busy}>Inspeccionar</button>
  </form>

  {#if inspection.error}
    <p class="hint-strip" role="alert">{inspection.error}</p>
  {/if}

  {#if inspection.value}
    <div class="sidebar-block">
      <p class="model-name">{inspection.value.repoId}</p>
      <p class="model-meta">
        {inspection.value.architecture} · {inspection.value.quantization} · {megabytes} MB · {inspection
          .value.files.length} archivos
      </p>
      {#if inspection.value.supported}
        <button
          class="btn"
          type="button"
          disabled={inspection.busy}
          onclick={() => downloadRepository(inspection.value!.repoId)}
        >
          Descargar
        </button>
      {:else}
        <p class="hint-strip" role="alert">No compatible: {inspection.value.problem}</p>
      {/if}
    </div>
  {/if}

  {#if downloads.entries.length > 0}
    <ul class="model-list" aria-label="Descargas en curso">
      {#each downloads.entries as entry (entry.repoId + "/" + entry.file)}
        <li class="model-row">
          <div>
            <p class="model-meta">{entry.file}</p>
            <progress
              class="meter"
              aria-label={`Descarga de ${entry.file}`}
              max="100"
              value={percentOf(entry.bytesDone, entry.bytesTotal)}
            ></progress>
          </div>
          <span class="model-meta">{percentOf(entry.bytesDone, entry.bytesTotal)} %</span>
        </li>
      {/each}
    </ul>
  {/if}

  <InstalledModelsList />
</section>
