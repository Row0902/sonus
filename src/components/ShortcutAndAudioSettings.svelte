<section id="ajustes" aria-labelledby="titulo-ajustes">
  <h2 id="titulo-ajustes">Ajustes de atajo y audio</h2>

  <form aria-describedby="ajustes-pendiente">
    <fieldset>
      <legend>Atajo de dictado</legend>
      <label for="shortcut">Combinación de teclas</label>
      <input id="shortcut" name="shortcut" type="text" value="Ctrl+Shift+Space" readonly />
    </fieldset>

    <fieldset>
      <legend>Retroalimentación sonora</legend>
      <input id="cue-tones" name="cue-tones" type="checkbox" checked />
      <label for="cue-tones">Pitidos sutiles al iniciar y detener la captura</label>
    </fieldset>

    <fieldset>
      <legend>Ciclo de vida del modelo</legend>
      <label for="idle-minutes">Minutos de inactividad antes de descargar el modelo</label>
      <input
        id="idle-minutes"
        name="idle-minutes"
        type="number"
        min="1"
        max="120"
        step="1"
        value="10"
      />
    </fieldset>
  </form>
  <p id="ajustes-pendiente">
    Estos controles se guardan con el plugin de almacenamiento cuando los ajustes se persistan; hoy son de
    solo lectura.
  </p>
</section>
