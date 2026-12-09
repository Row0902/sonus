<script lang="ts">
  import { dictation } from "../state.svelte";
  import { activeModel } from "../state.svelte";

  const engineLabel = $derived.by(() => {
    const model = activeModel();
    if (!model) {
      return "Sin motor cargado · ningún modelo activo";
    }
    return `${model.name} (${model.quantization}) · ${dictation.message}`;
  });
</script>

<header class="section-head">
  <div>
    <h1 class="section-title">Dictado en Tiempo Real</h1>
    <p class="breadcrumb">Inicio / Estado</p>
  </div>
  <p class="engine-pill">
    <span class="status-dot" aria-hidden="true"></span>
    <span>{engineLabel}</span>
  </p>
</header>
