<script lang="ts">
  import HardwareStatusBanner from "./components/HardwareStatusBanner.svelte";
  import HuggingFaceModelExplorer from "./components/HuggingFaceModelExplorer.svelte";
  import InstalledModelsList from "./components/InstalledModelsList.svelte";
  import ShortcutAndAudioSettings from "./components/ShortcutAndAudioSettings.svelte";
</script>

<a class="skip-link" href="#contenido">Saltar al contenido principal</a>

<header class="app-header">
  <h1 class="app-title">Sonus</h1>
  <p class="app-tagline">Dictado por voz global, 100 % offline.</p>
</header>

<nav aria-label="Secciones de Sonus" class="app-nav">
  <ul class="nav-list">
    <li><a href="#estado" aria-current="page">Estado</a></li>
    <li><a href="#modelos">Modelos</a></li>
    <li><a href="#hardware">Hardware</a></li>
    <li><a href="#ajustes">Ajustes</a></li>
  </ul>
</nav>

<main id="contenido" class="app-main">
  <HardwareStatusBanner />
  <HuggingFaceModelExplorer />
  <InstalledModelsList />
  <ShortcutAndAudioSettings />
</main>
