<script lang="ts">
  import InstalledModelsList from "./InstalledModelsList.svelte";

  function preventSubmit(event: SubmitEvent): void {
    event.preventDefault();
  }
</script>

<section class="panel" aria-labelledby="titulo-modelos">
  <h2 class="panel-title" id="titulo-modelos">Hugging Face</h2>

  <form class="repo-form" aria-describedby="catalogo-pendiente" onsubmit={preventSubmit}>
    <label class="sr-only" for="repo-id">Repositorio</label>
    <input
      id="repo-id"
      class="repo-input"
      name="repo-id"
      type="text"
      readonly
      placeholder="owner/repo"
    />
    <button class="btn btn--primary" type="submit" disabled>Inspeccionar</button>
  </form>
  <p class="metric-detail" id="catalogo-pendiente">Catálogo: pendiente de IPC</p>

  <InstalledModelsList />
</section>
