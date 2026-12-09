<script lang="ts">
  import InstalledModelsList from "./InstalledModelsList.svelte";

  function preventSubmit(event: SubmitEvent): void {
    event.preventDefault();
  }
</script>

<section class="panel" id="modelos" tabindex="-1" aria-labelledby="titulo-modelos">
  <h2 class="panel-title" id="titulo-modelos">Gestor de Modelos de Hugging Face</h2>
  <p class="metric-detail">Modelos ASR · Descarga desde Hugging Face</p>

  <form class="repo-form" aria-describedby="catalogo-pendiente" onsubmit={preventSubmit}>
    <label class="sr-only" for="repo-id">Repositorio de Hugging Face</label>
    <input
      id="repo-id"
      class="repo-input"
      name="repo-id"
      type="text"
      readonly
      placeholder="Pegar Repo ID de Hugging Face… (ej. istupakov/parakeet-tdt-0.6b-v2-onnx)"
    />
    <button class="btn btn--primary" type="submit" disabled>Inspeccionar &amp; Descargar</button>
  </form>
  <p class="metric-detail" id="catalogo-pendiente">
    La consulta al catálogo se habilita cuando exista el comando IPC de modelos; hoy el gestor solo
    muestra el inventario conocido.
  </p>

  <InstalledModelsList />
</section>
