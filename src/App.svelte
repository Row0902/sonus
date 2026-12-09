<script lang="ts">
  import { onMount } from "svelte";
  import AppSidebar from "./components/AppSidebar.svelte";
  import HardwareView from "./views/HardwareView.svelte";
  import ModelsView from "./views/ModelsView.svelte";
  import SettingsView from "./views/SettingsView.svelte";
  import StateView from "./views/StateView.svelte";
  import { ROUTES, currentLabel, goTo, router, startRouter } from "./router.svelte";
  import { hardware, refreshInventory } from "./state.svelte";

  // The inventory comes from the backend; there is no sample data to fall back on.
  void refreshInventory();

  const backend = $derived(hardware.profile?.backend ?? "detectando");
  const announcement = $derived(`Vista: ${currentLabel()}`);

  onMount(() => startRouter());

  // A view change moves focus to its heading, so the reader announces the new screen once.
  $effect(() => {
    const route = router.current;
    if (!route) {
      return;
    }
    document.title = `Sonus — ${currentLabel()}`;
    document.getElementById("view-title")?.focus();
  });

  /** Alt + digit jumps to the matching view. */
  function handleShortcut(event: KeyboardEvent): void {
    if (!event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    const match = ROUTES.find((route) => route.shortcut === event.key);
    if (!match) {
      return;
    }
    event.preventDefault();
    goTo(match.id);
  }
</script>

<svelte:window onkeydown={handleShortcut} />

<a class="skip-link" href="#view-title">Ir al contenido</a>

<p class="sr-only" role="status" aria-live="polite" aria-atomic="true">{announcement}</p>

<div class="app-shell">
  <AppSidebar />

  <main class="app-main">
    {#if router.current === "estado"}
      <StateView />
    {:else if router.current === "modelos"}
      <ModelsView />
    {:else if router.current === "hardware"}
      <HardwareView />
    {:else}
      <SettingsView />
    {/if}
  </main>

  <footer class="app-statusbar">
    <p>v0.1.0 · 100 % offline · {backend}</p>
    <p>Alt + 1…4 cambia de vista · ESC cancela</p>
  </footer>
</div>
