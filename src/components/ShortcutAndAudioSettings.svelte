<script lang="ts">
  import { behaviour, chooseListeningMode } from "../state.svelte";
</script>

<section class="panel" aria-labelledby="titulo-ajustes">
  <h2 class="panel-title" id="titulo-ajustes">Atajos y audio</h2>

  <form>
    <fieldset>
      <legend class="field-label">Atajo</legend>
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
      <legend class="field-label">Modo</legend>
      <label class="toggle-row">
        <input
          type="radio"
          name="mode"
          value="pushToTalk"
          checked={behaviour.listeningMode === "pushToTalk"}
          onchange={() => chooseListeningMode("pushToTalk")}
        />
        Push-to-Talk
      </label>
      <label class="toggle-row">
        <input
          type="radio"
          name="mode"
          value="activeListening"
          checked={behaviour.listeningMode === "activeListening"}
          onchange={() => chooseListeningMode("activeListening")}
        />
        Escucha activa
      </label>
      <p class="hint">
        {#if behaviour.listeningMode === "activeListening"}
          El turno se cierra tras una pausa de 800 ms; una respiración no lo corta.
        {:else}
          El turno dura mientras mantienes el atajo, sin esperar silencio al soltar.
        {/if}
      </p>
    </fieldset>

    <fieldset>
      <legend class="field-label">Audio</legend>
      <label class="toggle-row">
        <input type="checkbox" bind:checked={behaviour.cueTones} />
        Pitidos
      </label>
      <label class="toggle-row" for="idle-minutes">Minutos antes de descargar el modelo</label>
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

  <p class="metric-detail">Sin persistencia todavía</p>
</section>
