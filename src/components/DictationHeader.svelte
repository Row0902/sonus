<script lang="ts">
  import ViewHeader from "./ViewHeader.svelte";
  import { activeModel, dictation } from "../state.svelte";

  const status = $derived.by(() => {
    const model = activeModel();
    if (!model) {
      return `Sin motor · ${dictation.message}`;
    }
    return `${model.name} · ${model.quantization}`;
  });
</script>

<ViewHeader title="Dictado" breadcrumb="Estado" {status} />
