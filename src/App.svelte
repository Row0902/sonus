<script lang="ts">
  import AppSidebar from "./components/AppSidebar.svelte";
  import CaptureConsole from "./components/CaptureConsole.svelte";
  import DictationHeader from "./components/DictationHeader.svelte";
  import HardwareStatusBanner from "./components/HardwareStatusBanner.svelte";
  import HuggingFaceModelExplorer from "./components/HuggingFaceModelExplorer.svelte";
  import ShortcutAndAudioSettings from "./components/ShortcutAndAudioSettings.svelte";
  import { loadPreviewCatalogueWhenAvailable, hardware } from "./state.svelte";

  loadPreviewCatalogueWhenAvailable();

  const backend = $derived(hardware.profile?.backend ?? "detectando");

  const SECTION_SHORTCUTS: Readonly<Record<string, string>> = {
    "1": "estado",
    "2": "modelos",
    "3": "hardware",
    "4": "ajustes",
  };

  /** Moves focus to the section the Alt + digit shortcut names. */
  function handleShortcut(event: KeyboardEvent): void {
    if (!event.altKey || event.ctrlKey || event.metaKey) {
      return;
    }
    const sectionId = SECTION_SHORTCUTS[event.key];
    if (!sectionId) {
      return;
    }
    event.preventDefault();
    document.getElementById(sectionId)?.focus();
  }
</script>

<svelte:window onkeydown={handleShortcut} />

<a class="skip-link" href="#contenido">Saltar al contenido principal</a>

<div class="app-shell">
  <AppSidebar />

  <main id="contenido" class="app-main">
    <DictationHeader />
    <CaptureConsole />
    <HardwareStatusBanner />
    <HuggingFaceModelExplorer />
    <ShortcutAndAudioSettings />
  </main>

  <footer class="app-statusbar">
    <p>Inferencia 100 % offline · Sin telemetría · Backend {backend}</p>
    <p>Sonus v0.1.0 · Atajos globales · Modo accesible · Tecla ESC cancela</p>
  </footer>
</div>
