<script lang="ts">
  import { WebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { ROUTES, goTo, router } from "../router.svelte";
  import { dictation, hardware, level } from "../state.svelte";

  const meterPercent = $derived(Math.round(Math.min(Math.max(level.rms, 0), 1) * 100));
  const isCapturing = $derived(dictation.state === "listening");

  const hardwareLine = $derived.by(() => {
    const profile = hardware.profile;
    if (!profile) {
      return "Detectando hardware…";
    }
    return `${profile.backend} · ${profile.cpuPhysical} núcleos`;
  });

  /** Brings the focus-less HUD pill on screen. */
  async function revealHud(): Promise<void> {
    const hud = await WebviewWindow.getByLabel("hud");
    await hud?.show();
  }
</script>

<aside class="app-sidebar" aria-label="Navegación">
  <div class="sidebar-brand">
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
        <p class="brand-tagline">Dictado local</p>
      </div>
    </div>
    <p class="privacy-badge">100% OFFLINE</p>
  </div>

  <nav aria-label="Vistas">
    <ul class="nav-list">
      {#each ROUTES as route (route.id)}
        <li>
          <a
            class="nav-link"
            href="#/{route.id}"
            aria-current={router.current === route.id ? "page" : undefined}
            onclick={(event) => {
              event.preventDefault();
              goTo(route.id);
            }}
          >
            {route.label}
            <span class="nav-hint">Alt + {route.shortcut}</span>
          </a>
        </li>
      {/each}
    </ul>
  </nav>

  <div class="sidebar-scroll">
    <section class="sidebar-block" aria-labelledby="acceso-rapido">
      <h2 class="sidebar-block-title" id="acceso-rapido">Acceso rápido</h2>

      <p class="field-label">Atajo</p>
      <p>
        <span class="keycap">Ctrl</span> + <span class="keycap">Shift</span> +
        <span class="keycap">Espacio</span>
      </p>

      <p class="field-label">Modo</p>
      <p>Push-to-Talk</p>

      <p class="field-label" id="microfono-actual">
        Micrófono · {isCapturing ? "activo" : "en espera"}
      </p>
      <progress class="meter" aria-labelledby="microfono-actual" max="100" value={meterPercent}
      ></progress>
    </section>
  </div>

  <div class="sidebar-footer">
    <p class="status-dot">{hardwareLine}</p>
    <button class="btn" type="button" onclick={revealHud}>Ver HUD</button>
  </div>
</aside>
