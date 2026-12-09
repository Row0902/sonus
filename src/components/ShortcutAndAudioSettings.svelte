<script lang="ts">
  import { behaviour } from "../state.svelte";
</script>

<section class="panel" id="ajustes" tabindex="-1" aria-labelledby="titulo-ajustes">
  <h2 class="panel-title" id="titulo-ajustes">Configuración Global</h2>

  <form aria-describedby="ajustes-pendientes">
    <fieldset>
      <legend class="field-label">Atajo de dictado</legend>
      <label class="sr-only" for="shortcut">Combinación de teclas</label>
      <input
        id="shortcut"
        class="repo-input"
        name="shortcut"
        type="text"
        value="Ctrl+Shift+Space"
        readonly
      />
    </fieldset>

    <fieldset>
      <legend class="field-label">Modo de dictado</legend>
      <label class="toggle-row">
        <input type="radio" name="mode" value="push-to-talk" checked />
        Mantener para hablar (Push-to-Talk)
      </label>
      <label class="toggle-row">
        <input type="radio" name="mode" value="toggle" disabled />
        Alternar (Toggle) — se habilita con el atajo global
      </label>
    </fieldset>

    <fieldset>
      <legend class="field-label">Retroalimentación y ciclo de vida</legend>
      <label class="toggle-row">
        <input type="checkbox" bind:checked={behaviour.cueTones} />
        Pitidos sutiles al iniciar y detener la captura
      </label>
      <label class="toggle-row" for="idle-minutes">Minutos de inactividad antes de descargar el modelo</label>
      <input
        id="idle-minutes"
        class="repo-input"
        name="idle-minutes"
        type="number"
        min="1"
        max="120"
        step="1"
        value="10"
      />
    </fieldset>
  </form>

  <p class="metric-detail" id="ajustes-pendientes">
    Estos controles aún no se persisten: el almacenamiento de ajustes llega con los comandos IPC.
  </p>
</section>
