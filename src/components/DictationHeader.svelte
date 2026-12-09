<script lang="ts">
  import ViewHeader from "./ViewHeader.svelte";
  import { dictation, loaded } from "../state.svelte";

  const status = $derived(
    loaded.repoId ? `${loaded.repoId} · ${dictation.message}` : `Sin motor · ${dictation.message}`,
  );
</script>

<ViewHeader title="Dictado" breadcrumb="Estado" {status} />
