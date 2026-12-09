<script lang="ts">
  import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { dictation, hardware, level } from "../state.svelte";

  const meterPercent = $derived(Math.round(Math.min(Math.max(level.rms, 0), 1) * 100));
  const isCapturing = $derived(dictation.state === "listening");

  const hardwareLine = $derived.by(() => {
    const profile = hardware.profile;
    if (!profile) {
      return "Detectando hardware…";
    }
    return `Conectado local · ${profile.backend} · ${profile.cpuPhysical} núcleos físicos`;
  });

  /** Brings the focus-less HUD pill on screen; it never takes focus. */
  async function revealHud(): Promise<void> {
    const hud = await WebviewWindow.getByLabel("hud");
    await hud?.show();
  }
</script>

<aside class="app-sidebar" aria-label="Navegación y acceso rápido">
  <div>
    <div class="brand">
      <svg class="brand-mark" viewBox="0 0 48 48" role="img" aria-label="Sonus">
        <path
          d="M4 24h5l3-9 4 18 4-26 4 34 4-22 3 8h13"
          fill="none"
          stroke="currentColor"
          stroke-width="2.4"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
      <div>
        <p class="brand-name">Sonus</p>
        <p class="brand-tagline">Dictado Local Offline</p>
      </div>
    </div>
    <p class="privacy-badge">100% PRIVADO · OFFLINE</p>
  </div>

  <nav aria-label="Secciones de Sonus">
    <ul class="nav-list">
      <li>
        <a class="nav-link" href="#estado" aria-current="page">
          Estado &amp; Dictado <span class="nav-hint">Alt + 1</span>
        </a>
      </li>
      <li>
        <a class="nav-link" href="#modelos">
          Modelos &amp; Hugging Face <span class="nav-hint">Alt + 2</span>
        </a>
      </li>
      <li>
        <a class="nav-link" href="#hardware">
          Hardware &amp; Rendimiento <span class="nav-hint">Alt + 3</span>
        </a>
      </li>
      <li>
        <a class="nav-link" href="#ajustes">
          Configuración Global <span class="nav-hint">Alt + 4</span>
        </a>
      </li>
    </ul>
  </nav>

  <section class="sidebar-block" aria-labelledby="acceso-rapido">
    <h2 class="sidebar-block-title" id="acceso-rapido">Acceso Rápido</h2>

    <p class="field-label" id="atajo-actual">Atajo</p>
    <p aria-labelledby="atajo-actual">
      <span class="keycap">Ctrl</span> + <span class="keycap">Shift</span> +
      <span class="keycap">Espacio</span>
    </p>

    <p class="field-label">Modo</p>
    <p>Mantener para hablar (Push-to-Talk)</p>

    <p class="field-label" id="microfono-actual">Micrófono del sistema</p>
    <progress class="meter" aria-labelledby="microfono-actual" max="100" value={meterPercent}
    ></progress>
    <p class="metric-detail">
      {isCapturing ? "Capturando" : "En espera"} · nivel {meterPercent} %
    </p>
  </section>

  <div class="sidebar-footer">
    <p class="status-dot">{hardwareLine}</p>
    <p class="status-dot status-dot--idle">Sin telemetría · todo local</p>
    <p>
      <button class="btn" type="button" onclick={revealHud}>Ver HUD flotante</button>
    </p>
  </div>
</aside>
