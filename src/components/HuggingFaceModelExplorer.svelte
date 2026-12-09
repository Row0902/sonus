<script lang="ts">
  import { downloads } from "../state.svelte";

  function percentOf(bytesDone: number, bytesTotal: number): number {
    if (bytesTotal <= 0) {
      return 0;
    }
    return Math.min(100, Math.round((bytesDone / bytesTotal) * 100));
  }
</script>

<section id="modelos" aria-labelledby="titulo-modelos">
  <h2 id="titulo-modelos">Modelos de Hugging Face</h2>

  <form aria-describedby="catalogo-pendiente">
    <fieldset>
      <legend>Inspeccionar un repositorio</legend>
      <label for="repo-id">Identificador del repositorio</label>
      <input
        id="repo-id"
        name="repo-id"
        type="text"
        value="istupakov/parakeet-tdt-0.6b-v2-onnx"
        readonly
      />
      <button type="button" disabled>Inspeccionar repositorio</button>
    </fieldset>
  </form>
  <p id="catalogo-pendiente">
    La consulta al catálogo se conecta cuando el comando IPC de modelos exista; hoy la aplicación solo
    muestra descargas en curso.
  </p>

  {#if downloads.entries.length === 0}
    <p>No hay descargas en curso.</p>
  {:else}
    <ul>
      {#each downloads.entries as entry (entry.repoId + "/" + entry.file)}
        <li>
          <span>{entry.file}</span>
          <progress
            aria-label={`Descarga de ${entry.file}`}
            max="100"
            value={percentOf(entry.bytesDone, entry.bytesTotal)}
          ></progress>
          <span>{percentOf(entry.bytesDone, entry.bytesTotal)} %</span>
        </li>
      {/each}
    </ul>
  {/if}
</section>
