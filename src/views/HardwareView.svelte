<script lang="ts">
  import HardwareStatusBanner from "../components/HardwareStatusBanner.svelte";
  import ViewHeader from "../components/ViewHeader.svelte";
  import { hardware } from "../state.svelte";

  const status = $derived(
    hardware.profile ? `${hardware.profile.gpuClass} · ${hardware.profile.backend}` : "Detectando",
  );
</script>

<div class="view">
  <ViewHeader title="Hardware" breadcrumb="Rendimiento local" {status} />
  <HardwareStatusBanner />
</div>
