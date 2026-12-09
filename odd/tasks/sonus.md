# Sonus — dictado por voz global, offline, accesible y extensible

Aplicación de escritorio nativa (Tauri v2 + Rust Edition 2024 + Tailwind CSS v4.3) con soporte completo en
Windows 11 y arquitectura hexagonal aislada por `#[cfg(target_os = ...)]` para Linux y macOS futuros.
Pines de dependencias verificados en `CONTRACT.md` §2; toda desviación respecto al brief está registrada en el Log.

## Specs

S1. Stack obligatorio: Tauri v2, Rust Edition 2024, Tailwind CSS v4.3+, Vite + TypeScript vanilla. Las
   versiones exactas de cada dependencia son las verificadas contra crates.io/npm y fijadas en `CONTRACT.md`
   §2 (tabla de pines); ninguna versión no verificada entra a `Cargo.toml` ni a `package.json`.

S2. Identidad: nombre de app `Sonus`; crate y binario `name = "sonus"`; identificador Tauri
   `dev.rowellurbaezreyes.sonus`; directorio de modelos `app_data_dir()/models/`
   (`%APPDATA%\dev.rowellurbaezreyes.sonus\models\`).

S3. Aislamiento hexagonal: `domain/` y `application/` no pueden nombrar APIs de sistema operativo, crates de
   plataforma (`windows`, `enigo`, `arboard`, `cpal`) ni `tauri`. Los traits viven en `domain/ports.rs`:
   `HardwareProbe`, `ModelHub`, `AsrEngine`, `AudioCapture`, `TextInjector`, `PlatformNotifier`.
   `infrastructure/platform/mod.rs` re-exporta adaptadores por `#[cfg(target_os = "...")]`; `windows.rs`
   completo (DXGI + UIA) y `linux.rs` / `macos.rs` estructuralmente listos sin `unimplemented!()` en rutas
   alcanzables en Windows.

S4. Accesibilidad nativa primero: HTML5 semántico estricto (`<main>`, `<nav>`, `<section>`, `<button>`,
   `<dialog>`, `<progress>`, `<fieldset>`, `<legend>`), cero `div` interactivos falsos; estados del dictado
   anunciados con regiones `aria-live="polite"` / `aria-live="assertive"` y los textos exactos
   `"Sonus escuchando"`, `"Transcribiendo"`, `"Texto insertado"`; progreso de descarga de Hugging Face
   anunciado por `aria-live` sin saturar por frame de RMS. Anillo de foco
   `focus-visible:outline-2` de alto contraste, orden de tabulación lógico, `Escape` cierra modales y cancela
   dictado, cero trampas de foco. La ventana HUD flotante declara `focusable: false` y nunca roba el foco.

S5. Windows nativo: notificaciones a lectores de pantalla con `UiaRaiseNotificationEvent` (crate `windows`) y
   tonos sutiles de inicio/fin de captura generados en memoria con `cpal`, configurables y desactivables.

S6. Heurística ASR en tiempo real y bajo impacto (`model_selector.rs`): prioridad streaming sobre batch
   (`nemotron-3.5-asr-streaming`, `parakeet-tdt`, `moonshine-streaming`); GPU dedicada (DirectML y VRAM
   >= 2048 MB) prioriza `fp16`; CPU o gráficos integrados prioriza `int8`/`q8`, y `int4` cuando la RAM libre
   es < 4 GB; el resultado se expone como `RealtimePriorityScore`.

S7. Ciclo de vida y bajo impacto: idle-unload configurable (por defecto 10 minutos), objetivo en reposo
   < 25 MB de RAM y 0 % CPU, VAD ligero que filtra silencio antes del encoder, e `intra_op_num_threads`
   limitado al 50–75 % de los núcleos físicos reales para no degradar a NVDA/Narrator.

S8. Cliente Hugging Face desacoplado (`hf_client.rs`): inspección dinámica de archivos y cuantizaciones de
   cualquier `repo_id` y descarga por streaming con progreso emitido como evento.

S9. Entrega: 5 fases secuenciales; ninguna avanza sin `cargo check`, `cargo clippy -- -D warnings` y
   `npm run build` limpios más su commit. Conventional Commits; repositorio `Row0902/sonus` público como
   `origin`, rama `main`, `git push -u origin main`.

S10. Disciplina Rust: sin `unwrap()` / `expect()` en rutas de producción, errores con `thiserror` y `?`,
   newtypes para valores semánticos, type-state donde aplique, máximo 2 niveles de anidamiento, SRP.

S11. Nomenclatura declarativa (corrección del usuario, `CONTRACT.md` §4): cada función se nombra por la
   pregunta de dominio que responde (`restore_previous_clipboard_on_exit`,
   `select_lowest_latency_quantization_for`, `has_dedicated_gpu_above_vram_floor`), nunca por pasos
   mecánicos (`process_data`, `handle_event`, `do_inference`); toda unidad o concepto de una firma pública
   viaja en un newtype (`SampleRateHz`, `RamMb`, `VramMb`, `RepoId`, `PhysicalCoreBudget`), nunca como
   primitivo suelto; y los casos de uso se leen de arriba abajo como prosa, con predicados y
   transformaciones en funciones privadas autoexplicativas.

S12. Skills globales: antes de escribir código se cargan las skills globales de Rust idiomático y
   `contract-creator`; las reglas se aplican a los archivos que se escriben, no solo al índice. Auditar el
   código entregado contra las reglas abiertas y corregir lo que encuentren.

## Tasks

- T1 · Fase 1 · S1, S9 · inline · `chore:` + `docs:` — `CONTRACT.md`, git, repo remoto, push inicial
- T2 · Fase 2a · S1, S2, S4, S9 · inline — scaffolding Tauri v2 + Vite TS + Tailwind 4.3 (`feat:`)
- T3 · Fase 2b · S3, S5, S10 · writers paralelos — `domain/`, `ports`, adaptadores de plataforma (`feat:`)
- T4 · Fase 3 · S6, S8 · writer — `hf_client.rs` + `model_selector.rs` con tests (`feat:`)
- T5 · Fase 4 · S7, S10 · writer — audio `cpal`+`rubato`, adaptadores ASR, idle-unload, inyección (`feat:`)
- T6 · Fase 5 · S4, S5, S9 · inline + verificación — UI accesible, HUD, clippy/test/build, push (`feat:`)

Regla transversal aplicada a toda tarea: S11 (`CONTRACT.md` §4) rige nombres, newtypes y flujo en prosa.

## Log

L1 (solicitud original, verbatim):
# Objetivo
Construir **Sonus** (`sonus`), una aplicación de escritorio nativa, accesible, extensible y 100 % offline de dictado por voz global ("push-to-talk" y "toggle"), inspirada en FUTO Voice Input, utilizando **Tauri v2**, **Rust (Edition 2024)** y **Tailwind CSS v4.3+**.

Implementaremos primero el soporte completo para **Windows 11**, pero toda la arquitectura debe estar estrictamente aislada mediante puertos hexagonales y compilación condicional (`#[cfg(target_os = ...)]`) para permitir soporte futuro en **Linux (Wayland/X11 + AT-SPI)** y **macOS (VoiceOver/CoreGraphics)** sin modificar el dominio ni la capa de aplicación.

# Protocolo de Skills, Contratos y Control de Versiones (Obligatorio antes de codificar)
1. Verificación de Skills Globales: inspeccionar y cargar las skills globales de Rust idiomático y `contract-creator`; aplicar Newtypes, Type-State, max 2 niveles de anidamiento, sin `unwrap()`/`expect()` en producción, SRP.
2. Spec-Driven & Contract-First (`contract-creator`): generar `CONTRACT.md` en la raíz con invariantes, contratos de puertos hexagonales, esquema de eventos IPC de Tauri, comportamiento del motor ASR en tiempo real y criterios de aceptación de accesibilidad.
3. Inicialización del Repositorio y GitHub (`gh`): `git init` (rama `main`), `.gitignore` Rust/Tauri/Node, commits atómicos Conventional Commits (`chore:`, `docs:`, `feat:`, `refactor:`, `test:`); verificar `gh auth status` y ejecutar `gh repo create Row0902/sonus --public --source=. --remote=origin` (o `--private`), vincular `origin` y `git push -u origin main`.
4. Ejecución por Fases: 5 fases secuenciales y verificables; no avanzar sin `cargo check` / `cargo clippy -- -D warnings` / `npm run build` limpios y su commit.

# Identidad y Metadatos
Nombre `Sonus`; binario/crate `sonus` (`src-tauri/Cargo.toml` -> `name = "sonus"`); identificador Tauri `dev.rowellurbaezreyes.sonus`; datos/modelos `app_data_dir()/models/` (Windows: `%APPDATA%\dev.rowellurbaezreyes.sonus\models\`).

# Stack Tecnológico y Versiones Verificadas (Diciembre 2026)
Backend: Rust Edition 2024; `tauri = "2.13"` (`tauri-build = "2.5"`); plugins `tauri-plugin-global-shortcut = "2.4"`, `tauri-plugin-store = "2.2"`, `tauri-plugin-notification = "2.2"`; `ort = { version = "2.0.0-rc.14", features = ["directml", "download-binaries"] }`; `parakeet-rs = "0.4.4"` (streaming nativo en `nemotron-3.5-asr-streaming-0.6b-onnx` y `parakeet-tdt`); `tokenizers = "0.21"`; `sysinfo = "0.33"`; `[target.'cfg(windows)'.dependencies] windows = { version = "0.58", features = ["Win32_Graphics_Dxgi", "Win32_UI_Accessibility"] }`; `reqwest = { version = "0.12", features = ["json", "stream"] }`; `futures-util = "0.3"`; `cpal = "0.15"`; `rubato = "0.16"`; `enigo = "0.6"`; `arboard = "3.4"`; `tokio = { version = "1", features = ["full"] }`; `serde`, `serde_json`, `thiserror = "2"`, `async-trait = "0.1"`.
Frontend: Vite + TypeScript vanilla; `tailwindcss = "^4.3.5"` con `@tailwindcss/vite = "^4.1"` (`@import "tailwindcss";` y `@theme`); `@tauri-apps/api = "^2.13"`, `@tauri-apps/plugin-global-shortcut = "^2.4"`, `@tauri-apps/plugin-store = "^2.2"`.

# Requerimientos Críticos de Diseño
1. Accesibilidad Nativa First-Class (NVDA, Narrator, Orca, VoiceOver): HTML5 semántico estricto (`<main>`, `<nav>`, `<section>`, `<button>`, `<dialog>`, `<progress>`, `<fieldset>`, `<legend>`), sin `div` interactivos falsos; `aria-live="polite"` / `aria-live="assertive"` para el HUD y estados ("Sonus escuchando", "Transcribiendo", "Texto insertado", progreso HF) sin saturar por frame de RMS; en Windows `UiaRaiseNotificationEvent` vía crate `windows` y pitidos sutiles con `cpal`; foco: orden lógico, `focus-visible:outline-2` de alto contraste, `Escape` cierra modales/cancela dictado, cero trampas de foco; HUD con `focusable: false` para no robar el foco.
2. Priorización en Tiempo Real y Bajo Impacto: streaming sobre batch (`nemotron-3.5-asr-streaming`, `parakeet-tdt`, `moonshine-streaming`), latencia percibida < 200 ms; GPU dedicada (DirectML / VRAM >= 2048 MB) prioriza `fp16`, CPU/integrados prioriza `int8`/`q8` (`int4` si RAM libre < 4 GB) aprovechando AVX2; idle unload configurable (ej. 10 min) para < 25 MB RAM y 0 % CPU en reposo; VAD ligero antes del encoder; `intra_op_num_threads` al 50–75 % de núcleos físicos.
3. Arquitectura Cross-Platform Desacoplada: lista completa de archivos (CONTRACT.md, package.json, Cargo.toml, tauri.conf.json, capabilities/default.json, domain/{hardware,model,audio,ports}.rs, application/{model_selector,runtime_manager,dictation_usecase}.rs, infrastructure/platform/{mod,windows,linux,macos}.rs, infrastructure/{hf_client.rs,adapters/{mod,nemo_streaming,whisper_onnx,ctc_onnx}.rs,cpal_mic.rs,enigo_clipboard.rs}, commands/mod.rs, lib.rs).

# Plan de Trabajo por Fases
Fase 1: skills Rust + `contract-creator`, `CONTRACT.md`, git, `.gitignore`, repo `Row0902/sonus`, push inicial.
Fase 2: scaffolding Tauri v2 + Vite TS + Tailwind v4.3+, `capabilities/default.json` y `tauri.conf.json` (ventana principal accesible + HUD `focusable: false`); `domain/` e `infrastructure/platform/` (windows completo DXGI + UIA, linux/macos preparados).
Fase 3: `hf_client.rs` (inspección dinámica de archivos/cuantizaciones de cualquier `repo_id`) y `model_selector.rs` (streaming + bajo impacto según `HardwareProfile`).
Fase 4: captura `cpal` + `rubato`, tonos sutiles, adaptadores ASR en tiempo real (DirectML/CPU con límite seguro de hilos), idle-unload y `enigo_clipboard.rs`.
Fase 5: UI semántica Tailwind v4.3 (gestor de modelos HF, selector de hardware, atajos, HUD con `aria-live`), `cargo clippy -- -D warnings`, `cargo test`, `npm run build` y push final.

Nota del operador (no forma parte de L1): la auditoría de dependencias de L1 se registra en el Log como L2.

L2 (auditoría de dependencias pedida por el usuario, 2026-12-09; fuentes: `crates.io/api/v1/crates/<name>` y
`registry.npmjs.org/<pkg>/latest`, más `gh auth status`): el brief pedía versiones que no son las vigentes.
Confirmado que existen y son actuales: `tauri 2.13.0`, `tauri-plugin-global-shortcut 2.4.1`, `enigo 0.6.1`,
`thiserror 2.0.21`, `tailwindcss 4.3.5`, `@tailwindcss/vite 4.3.5`, `@tauri-apps/api 2.13.0`.
Corregido (no existe la versión pedida, o choca con otra dependencia): `ort` rc.14 → `=2.0.0-rc.15`
(`parakeet-rs 0.5.0` lo fija exacto; rc.15 sí expone `directml` y `download-binaries`); `parakeet-rs` 0.4.4 →
`0.5.0`; `tokenizers` 0.21 → `0.23` (`parakeet-rs` exige `^0.23.2`); `tauri-build` 2.5 → 2.8.0;
`tauri-plugin-store` 2.2 → 2.5.1; `tauri-plugin-notification` 2.2 → 2.8.1; `sysinfo` 0.33 → 0.40.5;
`windows` 0.58 → 0.101.0; `reqwest` 0.12 → 0.13.5; `cpal` 0.15 → 0.18.2; `rubato` 0.16 → 5.1.0;
`arboard` 3.4 → 3.7.0; frontend `vite` 8.4.2 y `typescript` 7.0.2. Repositorio: público, confirmado por el
usuario. `gh` autenticado como `Row0902` con scope `repo`.
Decisiones tomadas: (a) `ort` y `parakeet-rs` se declaran como dependencias opcionales detrás de la feature
`asr-onnx`, apagada por defecto, porque `download-binaries` descarga ONNX Runtime en build y el execution
provider DirectML no está probado hasta enlazarlo; se enciende en Fase 4 tras una compilación real.
(b) No verificado y por tanto no afirmado: existencia del repo HF `nemotron-3.5-asr-streaming-0.6b-onnx`,
superficie de streaming de `parakeet-rs` y enlace real de DirectML. Se prueba en Fase 4.

L3 (Fase 2a, decisiones y evidencia): scaffolding escrito a mano en vez de scaffolder interactivo, para que
cada versión sea la auditada en L2. `vite.config.ts` declara dos documentos de entrada (`index.html` ventana
principal accesible y `hud.html` overlay sin foco). `tauri.conf.json` declara la ventana `hud` con
`focusable: false`, `focus: false`, transparente y oculta. `capabilities/default.json` limita permisos a
core/event/window-hide/show, global-shortcut, notification y store. Se añaden `tracing` y
`tracing-subscriber` (ausentes en el brief) porque la disciplina de observabilidad exige logs estructurados y
la crate las necesita para diagnosticar el pipeline; se registran aquí como desviación. `ort` y
`parakeet-rs` quedan como dependencias opcionales tras la feature `asr-onnx` (apagada), según L2.
Iconos generados por código (`scripts/make-icons.py`) en lugar de binarios opacos; comando reproducible.
Evidencia: `npm install` 40 paquetes OK, `npm run build` OK (Tailwind 4.3.5, Vite 8.4.2, TypeScript 7.0.2),
`scripts/contract-check.sh` OK.

L4 (corrección del usuario, verbatim):

### Regla de Nomenclatura Declarativa (Lectura Natural)
- **Funciones y métodos como frases de intención:** Nombrar cada función por el efecto o pregunta de dominio que responde (`restore_previous_clipboard_on_exit`, `select_lowest_latency_quantization_for`, `has_dedicated_gpu_above_vram_floor`), nunca por detalles mecánicos genéricos (`process_data`, `handle_event`, `do_inference`).
- **Newtypes de dominio en lugar de primitivos sueltos:** Envolver unidades y conceptos clave (`SampleRateHz(u32)`, `Megabytes(u64)`, `RepoId(String)`, `PhysicalCoreBudget(usize)`) para que las firmas se lean sin ambigüedad ni comentarios explicativos.
- **Flujos lineales tipo prosa:** Extraer predicados y transformaciones a funciones privadas con nombres autoexplicativos de modo que los casos de uso (`dictation_usecase`, `model_selector`) se lean de arriba hacia abajo como una secuencia de pasos claros sin comentarios intermedios redundantes.

Interpretación aplicada: se aceptan los cuatro newtypes del ejemplo salvo `Megabytes`, que se parte en `RamMb` y
`VramMb` porque un único `Megabytes` permitiría pasar VRAM donde se espera RAM, que es exactamente la
ambigüedad que la regla prohíbe. La regla pasa a `CONTRACT.md` §4 con límites L16 y L17, y el código ya
escrito en `domain/` se renombra para cumplirla antes de continuar.

L5 (Fase 2 cerrada): evidencia observada. Dominio con 31 pruebas verdes, incluida
`probing_this_machine_reports_a_usable_profile`, que ejecuta el probe real de DXGI y `sysinfo` en este
equipo. `cargo clippy --all-targets -- -D warnings` sin avisos de lint; `scripts/contract-check.sh` PASA
(L1 capas, L5 HUD no enfocable, L16 nombres declarativos); `npm run build` OK. Adaptadores: `windows.rs`
completo (`sysinfo` 0.40 con `System::new_all()` y `physical_core_count()` que devuelven `Result`, DXGI con
`CreateDXGIFactory1::<IDXGIFactory1>()`, `EnumAdapters1`, `GetDesc1` y `DXGI_ADAPTER_FLAG_SOFTWARE.0` como
`i32`), `linux.rs` y `macos.rs` estructurales y `#[cfg]`-gateados, `mod.rs` como único punto de selección de
plataforma más alias `ActiveHardwareProbe` para que ningún otro archivo bifurque por SO. `lib.rs` emite
`hardware://profile` al completarse el probe.
Nota de operación: el runtime rechazó dos veces la admisión del subagente escritor ("Writer session Git
authority changed before admission") porque el repositorio nació dentro de esta misma sesión; la unidad se
ejecutó en línea como único camino permitido. Persisten 5 avisos de dependencias declaradas y aún no usadas
(`arboard`, `cpal`, `enigo`, `reqwest`, `rubato`), que consumen las fases 3 y 4.

L6 (directiva del usuario, resumen fiel con cadenas normativas verbatim): migrar el frontend de Vanilla TS a
**Svelte 5+ (Runes)** con `svelte` + `@sveltejs/vite-plugin-svelte`, manteniendo Vite como bundler SPA
estático para Tauri v2 y **Tailwind CSS v4.3.5**; dividir la UI en `HardwareStatusBanner.svelte`,
`HuggingFaceModelExplorer.svelte`, `InstalledModelsList.svelte`, `ShortcutAndAudioSettings.svelte`,
`FloatingHudPill.svelte`, conservando HTML5 semántico y `aria-live` (`polite` normal, `assertive` errores),
y usando `$state`, `$derived`, `$effect` con `{#each items as item (item.id)}` de claves estables para no
destruir el foco ni interrumpir NVDA/Narrator. Regla obligatoria: consultar la última versión estable real
(`crates.io/api/v1/crates/<crate>` `max_stable_version`, `npm view <paquete> version`) y la documentación
oficial de la versión exacta instalada (`docs.rs`, `~/.cargo/registry/src/`, docs de Svelte 5, Tauri v2 y
Tailwind v4) antes de escribir código de API no trivial; ajustar la implementación a la documentación real.
Actualizar `CONTRACT.md` (tabla de pines, Provenance) en cada dependencia nueva y hacer que
`scripts/contract-check.sh` verifique los invariantes del nuevo frontend. Guardar en memoria persistente las
cláusulas y patrones transversales (nomenclatura declarativa L16/L17, verificación contra registros
oficiales, aislamiento `#[cfg(target_os)]`, `scripts/contract-check.sh`) para actualizar la skill global
`contract-creator`. Verificar con `npm run build`, `cargo clippy --all-targets -- -D warnings` y
`scripts/contract-check.sh`, y commit atómico
`refactor(ui): migrate frontend to Svelte 5 runes and enforce latest verified deps`.

L7 (directiva Svelte 5 + verificación de versiones, ejecutada): se migró el frontend a Svelte 5 con runas
(`$state`, `$derived`, `$derived.by`), estado compartido en `src/state.svelte.ts` y `{#each ... (clave)}` con
claves estables, en cinco componentes: `HardwareStatusBanner.svelte`, `HuggingFaceModelExplorer.svelte`,
`InstalledModelsList.svelte`, `ShortcutAndAudioSettings.svelte`, `FloatingHudPill.svelte`. Versiones
consultadas antes de fijarlas: `svelte 5.60.2`, `@sveltejs/vite-plugin-svelte 7.3.3` (peers verificados:
vite ^8, svelte ^5.46.4), `svelte-check 4.7.9`. **Conflicto real detectado**: `svelte-check 4.7.9` declara
`peerDependencies.typescript ^5.0.0 || ^6.0.0`, así que TypeScript 7.0.2 solo entraba con resolución forzada;
se fijó `typescript ^6.0.3` (última de su línea) conservando el checker en su última versión, y se documentó
como la excepción permitida por la directiva. Se elevó `rust-version` a `1.100` a petición del usuario
(toolchain instalado 1.100.1). `npm run build` OK (125 módulos, bundle Svelte 45 kB) y
`svelte-check --fail-on-warnings` con 0 errores y 0 avisos. Se añadió L18/L19 a `CONTRACT.md` y al checker:
prohibición de `div`/`span` interactivos y de la sintaxis de eventos de Svelte 4 (`on:click`), más el gate de
avisos de Svelte.
**Incidente de entorno**: `cargo test` falló con `rustc-LLVM ERROR: IO failure on output stream: no space on
device`; el volumen D: estaba al 100% (700 KB libres) y `src-tauri/target` ocupaba 7.2 G. Se ejecutó
`cargo clean` (solo artefactos propios del proyecto) y se repitieron los gates con `CARGO_PROFILE_DEV_DEBUG=0`
y `CARGO_INCREMENTAL=0` para reducir el peso; no se borró nada ajeno al proyecto. Persisten 4 avisos de
dependencias de la fase 4 sin usar (`arboard`, `cpal`, `enigo`, `rubato`).

L8 (auditoría de skills tras la pregunta del usuario): se habían cargado los `SKILL.md` de `rust-skills` y
`contract-creator`, pero solo el índice. Se abrieron las reglas que aplican al código entregado
(`err-no-unwrap-prod`, `api-newtype-safety`, `name-weasel-words`, `async-no-lock-await`,
`test-no-tautological`) y produjeron cuatro correcciones reales: newtype `ByteCount` para tamaños de
transferencia (la confusión bytes/MiB ya había causado un error de compilación en el probe DXGI),
`RuntimeManager` → `ResidentEngine` (palabra comodín), eliminación de un test tautológico que repetía el
constante `SAMPLE_RATE_HZ`, y borrado del envoltorio `PartError`, que solo reenviaba a `PortError::Hub`.
Además: lints preventivos `await_holding_lock`/`await_holding_refcell_ref` y `cargo fmt --check` como L20.
Evidencia tras los cambios: 51 pruebas verdes, `cargo clippy --all-targets -- -D warnings` sin lints,
`scripts/contract-check.sh` PASA. Espacio en disco: 208 G libres.

L9 (Fase 4, primera rebanada: captura y conversión de audio): `infrastructure/cpal_mic.rs` con
`SixteenKilohertzResampler` (buffers de 1024 frames, `Fft` de rubato 5.1 con `FixedSync::Input`, flush del
tail), `CpalMicrophone` sobre `cpal 0.18` (formatos f32/i16/u16, error de dispositivo registrado sin abortar),
`CueTone::START`/`STOP` sintetizados en memoria con fundido de 5 ms y `play_cue_tone` por el dispositivo de
salida. APIs verificadas en el código fuente instalado, no de memoria: en cpal 0.18 `config.sample_rate` es un
`u32` plano, el callback de error recibe `cpal::Error`, y `Stream` no es `Send`, por lo que el puerto
`AudioCapture` perdió esa cota y `CONTRACT.md` §5 lo declara. En rubato 5.1 la API de slices desapareció:
`Fft::<f32>::new(rate_in, rate_out, chunk, canales, FixedSync::Input)` +
`process_into_buffer` sobre `audioadapter_buffers::direct::InterleavedSlice`. El primer test detectó que sin
flush se perdían los últimos milisegundos del dictado; se añadió `flush()` con dos pruebas.
Evidencia: 62 pruebas verdes, `cargo clippy --all-targets -- -D warnings` sin lints, `cargo fmt --check`
limpio, `scripts/contract-check.sh` PASA. Quedan sin usar `arboard` y `enigo` (siguiente rebanada).

L10 (levantar la app: verificación real, no afirmación): `npm run tauri dev` compila, enlaza y ejecuta
`sonus.exe`. Evidencia observada en el log de ejecución:
`hardware probe completed profile=HardwareProfile { cpu_physical: PhysicalCores(6), cpu_logical: LogicalCores(12), total_ram: RamMb(15681), gpu_class: Dedicated, vram: VramMb(495), backend: DirectMl }`.
Dos hallazgos: (a) el primer lanzamiento dejó un servidor Vite huérfano en el puerto 1420 y el segundo falló
con `vite:command-lock`; se identificó el PID por línea de comandos y se cerró solo ese proceso, sin tocar
otros `node.exe` del sistema. (b) Defecto real de diseño: el perfil de hardware se emitía en `setup()`, antes
de que el WebView montara sus listeners, así que la banda mostraba "Detectando hardware…" de forma permanente.
Se corrigió cacheando el perfil en un `OnceLock` y re-emitiéndolo cuando la ventana avisa
`sonus://frontend-ready` (frontend: `requestCachedState()` tras `beginStateStream()`).
Nota para la heurística: esta máquina reporta GPU *Dedicated* con solo 495 MB de VRAM, por debajo del piso de
2048 MB (L8), así que `prefers_half_precision_weights()` es falso y el selector elegirá int8, no fp16. El
dato corrige la suposición de que "GPU dedicada ⇒ fp16".
Evidencia tras el arreglo: 62 pruebas verdes, clippy sin lints, `cargo fmt --check` limpio,
`scripts/contract-check.sh` PASA, `svelte-check` 0 errores y 0 avisos, y la app sigue corriendo.

L11 (interfaz según la imagen de referencia): shell de dos columnas con barra lateral (marca, insignia
"100% PRIVADO · OFFLINE", navegación con atajos `Alt + 1..4` funcionando de verdad sobre `focus()`, bloque de
acceso rápido, estado y botón real que muestra el HUD), cabecera con píldora de motor, consola de captura con
medidor de nivel en `<canvas aria-hidden>` alimentado por el evento RMS real, tarjetas de hardware enlazadas
al probe (6 físicos / 12 hilos / 15681 MB / Dedicated 495 MB, con el aviso explícito de que 495 MB queda bajo el
piso de 2048 y por tanto la heurística elegirá int8), gestor de modelos con formulario y lista unificada por
estado, y configuración global. Decisiones de honestidad: no se copiaron del mockup la latencia ~115 ms, el
consumo "420 MB en uso"/"18 MB en reposo", la marca del CPU, el nombre del dispositivo de micrófono ni los
modelos; el catálogo de ejemplo vive en `src/fixtures/preview-catalogue.ts`, solo se carga con
`import.meta.env.DEV` y se muestra con insignia "Vista previa", y todas las acciones cuyo comando IPC no existe
están deshabilitadas con nota visible. Evidencia: `svelte-check` 0 errores y 0 avisos, `npm run build` OK
(15.18 kB de CSS), `scripts/contract-check.sh` PASA, app en ejecución sin errores en el log de Vite.

L12 (vistas dedicadas y tono breve): router por hash en `src/router.svelte.ts` (`ROUTES`, `goTo`,
`startRouter`, `currentLabel`); cada opción del menú renderiza solo su vista (`views/StateView`,
`ModelsView`, `HardwareView`, `SettingsView`) mediante un `{#if}` en `App.svelte`, sin apilar pantallas. La
navegación son enlaces reales con `aria-current="page"` y `Alt + 1..4` reutiliza el mismo `goTo`. Al cambiar de
vista el foco se mueve al `h1` (`tabindex="-1"`) y una única región `aria-live="polite"` anuncia "Vista: …",
una sola vez. Texto recortado: se eliminaron el párrafo largo de ayuda, la nota extensa del catálogo y la
explicación de ajustes; quedan rótulos cortos ("Catálogo: pendiente de IPC", "Acciones: pendientes de IPC",
"Sin persistencia todavía"), que siguen siendo veraces. Encaje en escritorio: `app-shell` con
`height: 100vh; overflow: hidden`, `app-main` con `min-height: 0` y su propio scroll con
`scrollbar-gutter: stable` (evita el salto entre vistas), barra lateral con zona desplazable propia
(`sidebar-scroll`) y cabecera/marca y barra inferior ancladas con `flex: none`, más `body { overflow: hidden }`.
Evidencia: `svelte-check` 0 errores y 0 avisos, `npm run build` OK, `scripts/contract-check.sh` PASA, app en
ejecución sin errores de Vite.

L13 (ventana HUD): los seis flags de `tauri.conf.json` ya estaban (`visible:false`, `focusable:false`,
`decorations:false`, `transparent:true`, `alwaysOnTop:true`, `skipTaskbar:true`) y se verificaron leyendo el
JSON, no a ojo. Lo que faltaba era la lógica de presentación: se añadió `infrastructure/hud_window.rs` con dos
funciones puras y probadas — `top_centered_in(WorkArea, WindowSize)` (centrado horizontal, margen superior de
24 px, sin salirse del área de trabajo si la ventana es más ancha, y margen limitado a media altura) y
`HudPolicy::is_visible_for(DictationState)` (oculto en `idle` salvo preferencia "mantener visible en reposo";
visible en escucha, transcripción, insertado y error) — más el adaptador `HudWindow`, que oculta o coloca en el
`work_area()` del monitor activo (con reserva al primario) y aplica `set_ignore_cursor_events(true)` antes de
mostrar. `lib.rs` aplica estado `idle` al arrancar y se suscribe a `dictation://state` con `listen_any`, de modo
que cada transición futura del controlador moverá el HUD sin cableado extra. Frontend: `FloatingHudPill` muestra
solo estado, barra de nivel y transcripción parcial; la barra se renderiza únicamente mientras escucha (sin
residuos en reposo) y la transcripción usa elipsis en una línea. `hud.html` marca el documento con
`hud-document` para que WebView2 no pinte blanco detrás de la transparencia. Nuevo evento
`dictation://transcript` documentado en `CONTRACT.md` §6 (todavía sin emisor: lo producirá el motor ASR).
Evidencia: 68 pruebas verdes (6 nuevas de HUD), `cargo check --all-targets` OK, `npm run build` OK,
`svelte-check` 0 errores y 0 avisos, `scripts/contract-check.sh` PASA.

L14 (Fase 4, segunda rebanada): `infrastructure/enigo_clipboard.rs` — inyección por portapapeles con
`arboard 3.7` y pegado con `enigo 0.6`, restaurando lo que había en toda ruta de salida. API verificada en el
código instalado: `key` vive en el trait `enigo::Keyboard` (no inherente) y `Enigo::new(&Settings::default())`
abre el backend por sesión; se probó que sin el trait el compilador lo rechaza. La restauración se decide con
una función pura (`RestorePlan::PutBack`/`Clear`) y se registra sin fallar, porque el texto ya está en la
ventana destino. `application/dictation_usecase.rs` — flujo completo `begin → finish → invertir` con
`DictationObserver` para estado y nivel; los frames se acumulan en `Arc<Mutex<VecDeque<AudioFrame>>>` compartido
con el callback de captura (nunca se retiene el candado a través de un `await`) y se vacían antes de alimentar al
motor. Defecto detectado por las pruebas: el `?` de `engine.finish()` saltaba el anuncio de estado `error`; se
corrigió para que toda ruta de fallo (parada del dispositivo, motor sin palabras, inyección rechazada) anuncie
`error` antes de devolver. Los cuatro tests nuevos cubren sesión completa con inyección y tres anuncios, motor
sin palabras, cancelación y doble `begin`.
Evidencia: 76 pruebas verdes, `cargo clippy --all-targets -- -D warnings` sin lints, `cargo fmt --check` limpio,
`npm run build` OK, `scripts/contract-check.sh` PASA. Ya no quedan avisos de dependencias sin usar: `arboard` y
`enigo` están en uso.
Pendiente real, sin adornos: (a) cablear el flujo al atajo global en un hilo dedicado, porque `AudioCapture` no
es `Send` y el estado de Tauri sí lo exige; (b) implementar los adaptadores ONNX tras la feature `asr-onnx`,
única incógnita grande (enlace de DirectML y API de streaming de `parakeet-rs`); (c) hipótesis parciales en vivo,
que necesitan la bomba asíncrona de frames; (d) comandos IPC de modelos y persistencia de ajustes; (e) icono de
bandeja.

L15 (atajo global y modelo de hilos): `dictation_runtime.rs` es la raíz de composición. Reconciliación
necesaria: `AudioCapture` no es `Send` (el stream de WASAPI pertenece al hilo y apartamento COM que lo abrió)
mientras el estado de Tauri exige `Send + Sync`; se resolvió dando al flujo su propio hilo con un runtime Tokio
de un solo hilo y exponiendo solo `DictationHandle` (un `Sender` de comandos). `command_for_state` mapea
`Pressed → Begin` y `Released → Finish`, con test. `WindowObserver` emite `dictation://state` y
`dictation://level`, este último limitado por `LevelThrottle` a 33 ms (test de primer frame, frame dentro del
intervalo y frame posterior). `NoModelEngine` sustituye al motor real con honestidad: abre micrófono, publica
nivel y al cerrar informa `no model is loaded` en lugar de inyectar texto inventado. El notificador UIA se
construye con `notifier_for_window`, que resuelve el `HWND` en `platform/mod.rs` para que `lib.rs` no bifurque
por SO, con reserva `unavailable_notifier()` si no hay ventana.
Incidente de entorno: el primer lanzamiento falló con `Access is denied` al reemplazar `sonus.exe` porque una
instancia anterior seguía viva y mi limpieza por línea de comandos no la alcanzó; se detuvo por nombre de
proceso. También queda el aviso preexistente de colisión de nombre entre los targets `bin` y `lib` de cargo
(`sonus.pdb`), que es ruido conocido de la plantilla de Tauri y no un error de este cambio.
Evidencia observada en ejecución: `INFO sonus: the dictation shortcut is armed` y el probe de hardware, con la
app viva. Evidencia de pruebas: 82 verdes, clippy sin lints, `cargo fmt --check` limpio,
`scripts/contract-check.sh` PASA. No verificado por mí: la pulsación real del atajo (no inyecto entrada), de
modo que el camino `Pressed → captura` está razonado desde los tests, no observado.

L16 (Fase 4, adaptador ONNX y el enlace): `infrastructure/adapters/parakeet_onnx.rs` implementa `AsrEngine`
sobre `parakeet-rs 0.5` con `ort 2.0.0-rc.15` (`directml`, `download-binaries`), tras la feature `asr-onnx`
apagada por defecto; `active_engine` es el único punto que decide qué implementación existe. La
transcripción es síncrona y cara en CPU, así que va por `spawn_blocking` (regla `async-spawn-blocking`), y el
presupuesto de hilos sale del `HardwareProfile` vía `ModelConfig::with_intra_threads`, que es el límite L10
aplicado de verdad. Correcciones de API que solo aparecieron compilando: `ExecutionConfig` es `ModelConfig`,
es `non_exhaustive` y solo se llena con builders; `Parakeet::from_pretrained` recibe `(path, Option<Config>)`;
`ExecutionProvider` expone `Cuda`/`CoreML` solo con sus features, así que un build Windows mapea a `Cpu` en
vez de nombrar una variante inexistente; `finish` del puerto devuelve el evento, no un `Option`.
El probe de hardware pasó a ejecutarse **una vez, síncrono y antes** de arrancar el hilo de dictado: antes
corría en una tarea async después de crear el motor y `PROBED_HARDWARE` llegaba vacío (la misma carrera que ya
se había corregido en el HUD).
Enlace: cinco intentos con error distinto cada uno. (1) defecto de Tauri → `LNK2038` por `/MT` de
`static_vcruntime` contra `/MD` de `tokenizers`; (2) `+crt-static` → `LNK2038` de `ort-sys` precompilado
contra `esaxx` ya estático; (3) `load-dynamic` → idéntico, porque el shim de la C API sigue siendo C++;
(4) anular `/DEFAULTLIB:libcmt` a mano → `LNK2001` en `__chkstk` y luego en `_DllMainCRTStartup`,
`_Init_thread_*`; (5) la que funciona: stub `vendor/static-vcruntime` con `[patch.crates-io]` más
`CFLAGS`/`CXXFLAGS=-MD` en `.cargo/config.toml`, y `reqwest` con `native-tls` para eliminar `aws-lc-sys`.
Causa raíz: `esaxx-rs` llama `.static_crt(true)` en su build script y compila siempre `/MT`, mientras `ort-sys`
publica objetos `/MD` que no se pueden reconstruir.
Evidencia final: `cargo test` 82 verdes (feature apagada), `cargo test --features asr-onnx` 88 verdes
(6 nuevas del adaptador), `cargo clippy --all-targets` sin lints en ambas configuraciones, `cargo fmt --check`
limpio, `npm run build` OK, `scripts/contract-check.sh` PASA.
Pendiente para activar transcripción real: (a) decidir si `asr-onnx` pasa a default y cómo se distribuye
`onnxruntime.dll` en el bundle; (b) descargar un modelo real (`istupakov/parakeet-tdt-0.6b-v2-onnx`) y cargarlo
desde `models/`; (c) comandos IPC de modelos para que el gestor deje de estar deshabilitado.

L17 (Fase 5, comandos IPC de modelos): `src/commands/mod.rs` con cuatro comandos — `inspect_repository`,
`download_model`, `installed_models`, `activate_model` — registrados en `invoke_handler` y respaldados por
`ModelCommands` como estado de Tauri. El progreso de descarga sale por `models://download-progress` con un
`ProgressReporter` que emite eventos, y las decisiones con lógica viven en funciones puras con test:
`is_repository_metadata` (no descargar README, LICENSE, imágenes ni dotfiles), `downloadable_files`,
`infer_quantization_from` (gana la variante más pequeña cuando el repo ofrece varias), `repo_id_from_directory`
y `installed_models_under` (probada con un directorio temporal real).
Cambios de diseño que los comandos exigieron: `AsrEngine::load` recibe `&RepoId` en vez de un `ModelManifest`
(el adaptador resuelve su propio directorio, así el llamador no puede describir un modelo que no está en
disco); `model_directory_for` se movió al dominio y ahora produce `models/<owner>/<name>`, porque el esquema
plano `owner-name` no se puede invertir cuando algún segmento contiene guion; `RepoId` expone `owner()` y
`name()`; `DictationCommand` dejó de ser `Copy` al llevar `Load(RepoId)` y el hilo ejecuta la carga.
Frontend: entrada de repositorio editable, inspección real, descarga con progreso, inventario desde el backend
y botón Activar que pide la carga al hilo; se eliminó el catálogo de ejemplo `src/fixtures/preview-catalogue.ts`
porque ya no hace falta fingir datos.
Evidencia: 94 pruebas verdes (12 nuevas), `cargo clippy --all-targets -- -D warnings` sin lints,
`cargo fmt --check` limpio, `svelte-check` 0 errores y 0 avisos, `npm run build` OK,
`scripts/contract-check.sh` PASA.

L18 (verificación en ejecución, no en teoría): la app se levantó con
`npm run tauri dev --features asr-onnx` y quedó corriendo con `the dictation shortcut is armed` y el probe de
hardware. Dos verificaciones en vivo: `tests/live_hub.rs` (ignorada por defecto) consultó el catálogo real de
`istupakov/parakeet-tdt-0.6b-v2-onnx` y devolvió sus 10 archivos con tamaños; y una prueba con la feature
activa llamó a `ort::init().build()` con éxito, demostrando que el runtime carga en ejecución — algo que un
enlace correcto no prueba. Dato de empaquetado que esto resolvió: el paquete `download-binaries` de ort trae una
biblioteca **estática** de 360 MB más `DirectML.dll`, así que no hay `onnxruntime.dll` que distribuir; el
runtime vive dentro del ejecutable y `copy-dylibs` deja `DirectML.dll` junto a él.
Defecto que encontró la sonda en vivo: mi regla de descarga bajaba el repositorio completo (3.1 GB) porque ese
checkpoint publica `int8` y fp32 a la vez. Se sustituyó por `files_to_download`, que conserva archivos de
soporte, la variante elegida y los grafos ONNX menores de 1 MiB (donde está el preprocesador `nemo128.onnx`);
con la forma real del catálogo, int8 queda por debajo de 700 MB frente a 3.1 GB. Dos pruebas nuevas fijan la
regla, incluida la del repositorio que solo publica precisión completa.
Evidencia: 96 pruebas en la suite normal, 97 con `asr-onnx`, clippy sin lints en ambas, `fmt` limpio,
`svelte-check` 0/0, `npm run build` OK, `scripts/contract-check.sh` PASA.

L19 (defecto reportado por el usuario: "ese modelo no puede pesar 5 MB"): tres causas, las tres mías.
(1) `files_to_download` descartaba los `.onnx.data`, y en los checkpoints multi-grafo ahí están los
tensores: `encoder.onnx` son 2.6 MB de grafo y `encoder.onnx.data` son 690 MB de pesos, así que se descargó
un modelo de 5 MB que no podía cargar nada. Ahora un `.onnx.data` se conserva exactamente cuando se conserva
su propio grafo, con prueba que fija la forma real del repositorio.
(2) La cuantización se infería solo de los nombres de archivo, y ese repo rotula el int4 en el **nombre del
repositorio** (`-onnx-int4`) mientras sus archivos se llaman `encoder.onnx`. Ahora el nombre del repo manda
cuando los archivos no dicen nada.
(3) La interfaz mostraba "Cargado" porque `activate_model` solo enviaba la orden al hilo; nadie confirmaba la
carga. Ahora el hilo emite `models://loaded` con `{repoId, ok, error}` y la interfaz refleja el resultado real.
Hallazgo adicional, con evidencia del código instalado: `parakeet-rs 0.5` carga **un grafo único**
(`model.onnx`, `model_fp16.onnx`, `model_int8.onnx`, `model_q4.onnx`, con reserva a cualquier `.onnx`) más
`tokenizer.json`. Los repos probados no cumplen ese formato: `onnx-community/nemotron-…-int4` es multi-grafo
(encoder/decoder/joint) y `istupakov/parakeet-tdt-0.6b-v2-onnx` no trae `tokenizer.json`. Se añadió
`engine_layout_problem`, que se evalúa en la inspección y **bloquea la descarga** con el motivo, para no volver
a bajar tres cuartos de gigabyte inutilizables.
Evidencia: 101 pruebas (apagada) y 106 (con `asr-onnx`), clippy sin lints en ambas, `fmt` limpio,
`svelte-check` 0/0, `npm run build` OK, `scripts/contract-check.sh` PASA.
Pendiente de decisión del usuario: soportar subcarpetas (`altunenes/parakeet-rs/cohere-transcribe-2.0`),
elegir un repo con `model*.onnx` + `tokenizer.json`, o cambiar al adaptador Whisper ONNX multi-grafo.

L20 (ids con subcarpeta, decidido por el usuario): `RepoId` acepta `owner/name[/sub/dir…]` con validación de
segmentos (`""`, `.` y `..` rechazados, mínimo dos). `repository()` devuelve lo que direcciona la API del Hub
(`owner/name`) y `subpath()` la carpeta. El catálogo se filtra por esa carpeta y **se le quita el prefijo** para
nombrar archivos en disco, mientras la URL de descarga lo **vuelve a componer**: el Hub sirve rutas dentro de un
repositorio, no sub-repositorios. `model_directory_for` reproduce la ruta completa en disco, y el inventario
recorre hasta cuatro niveles considerando modelo a todo directorio que contenga archivos, de modo que
`models/altunenes/parakeet-rs/cohere-transcribe-2.0` se lee de vuelta con su id completo y `activate_model` usa
el mismo mapeo (antes lo ignoraba y habría apuntado a la carpeta equivocada).
Verificación en vivo: `altunenes/parakeet-rs/cohere-transcribe-2.0` lista exactamente sus 13 archivos con
tamaños reales (7.6 MB de grafo `encoder_model_quantized.onnx` junto a 2.9 GB de `encoder_model_quantized.onnx.data`).
Esa verificación también demostró que el modelo **sigue siendo multi-grafo**: no hay `model*.onnx`, así que el
adaptador actual no lo carga; la prueba en vivo se ajustó para afirmar lo que debe garantizar el id de
directorio (listar solo lo suyo) y deja la compatibilidad al `engine_layout_problem`, que es unitario.
Hueco adicional encontrado por la misma sonda: algunos checkpoints nombran los tensores `*.onnx_data` y no
`*.onnx.data`; `is_external_data` reconoce ambas formas y hay prueba.
Evidencia: 109 pruebas (apagada) y 114 (con `asr-onnx`), clippy sin lints en ambas, `fmt` limpio,
`npm run build` OK, `scripts/contract-check.sh` PASA.

L21 (defecto reportado con captura: "No compatible: the engine loads a single model*.onnx graph; this
repository splits encoder/decoder/joint" y "TENEMOS QUE SOLUCIONARLO PARA QUE PUEDA SOPORTARLO,
INVESTIGA EN LA DOCS DE LA API DE HUGGING FACE"): el mensaje era correcto, el motor insuficiente. Se
investigó la API real del Hub y el checkpoint, no su README: `?blobs=true` da tamaños por archivo y
`/resolve/main/<ruta>` sirve rutas dentro de un repositorio. `onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4`
publica `genai_config.json` con su propio contrato (encoder/decoder/joiner, 128 mels, blank 13087) y tres
grafos con tensores externos: 755 MB, no 5 MB.
Se escribió el motor que ese contrato describe, y se probó **antes** de integrarlo: un arnés fuera de la
app transcribió un WAV de referencia y el texto coincidió con la locución real. La interfaz de cada grafo
se leyó de los modelos descargados y no se supuso: encoder `audio_signal [1,65,128]` con cachés
`[1,24,56,1024]` y `[1,24,1024,8]`, decoder LSTM `[2,1,640]`, joiner `[1,1,1,13088]`. Dos detalles que solo
aparecen al ejecutar: el joiner quiere `decoder_output` como `[batch, steps, hidden]` aunque el decoder lo
emita como `[steps, hidden, batch]`, y el runtime permite **un** entorno por proceso, así que se comparte
uno en vez de crear uno por grafo.
Entregado: `domain/genai_speech.rs` (manifiesto tipado + detokenizador tolerante, porque el
`tokenizer.json` de estos repos usa una clave que el parser estricto rechaza), `infrastructure/mel_frontend.rs`
(log-mel NeMo: preénfasis, Hann centrada, escala slaney, `ln(x + log_eps)`), `adapters/genai_speech.rs`
(streaming con cachés y decodificación voraz) y `adapters/onnx_engine.rs`, que elige motor según el
directorio. Las reglas de descarga reconocen el nuevo layout y **conservan todos los grafos con sus
tensores**; la detección de layout deja de bloquear este repositorio y sigue bloqueando lo que no puede
ejecutar, diciendo qué falta.
Verificación: 136 pruebas sin red, clippy limpio con y sin `asr-onnx`, `fmt` limpio, `svelte-check` 0/0;
y una prueba ignorada de extremo a extremo con el adaptador de producción transcribe el WAV de referencia:
"And so my fellow Americans ask not what your country can do for you. Ask what you can do for your country"
(11 s de audio en 10 s, CPU). El modelo se descarga del cliente y vive en `%APPDATA%`; **nunca** se
empaqueta con la app.
Pendiente declarado: el camino DirectML para estos grafos no está probado, así que la inferencia se declara
en CPU; el VAD `silero_vad.onnx` se descarga pero aún no se usa; las hipótesis parciales en vivo siguen sin
emisor.

L22 (petición del usuario, verbatim): «Cuando dicto la transcripción no se hace completa y no me gusta que
todo lo que digo se copie automáticamente al portapapeles».
(a) Portapapeles: se elimina del camino de inyección. `ClipboardInjector` (pegar con Ctrl+V y restaurar) se
sustituye por `TypingInjector`, que escribe el texto como eventos de teclado Unicode; la dependencia `arboard`
sale del proyecto y la cláusula §1 de `CONTRACT.md` pasa a exigir que el portapapeles **nunca** se escriba,
con verificación mecánica en `scripts/contract-check.sh` (comprobada: falla si un archivo menciona `arboard`
o `set_text`, y pasa en el árbol limpio).
(b) Transcripción incompleta: medida con el dispositivo real, no supuesta. Abrir el micrófono y recibir el
primer frame tarda **564 ms** la primera vez y **97-106 ms** las siguientes; en régimen entrega 16 080
muestras por segundo, así que no se pierde audio en el medio. El motor sí transcribe completo: un WAV de 33 s
sale entero y correcto. La pérdida está al principio de cada dictado, mientras el dispositivo abre.

L23 (decisión del usuario, eligió "solo precalentar al activar"): no se mantiene el micrófono abierto ni se
añade pre-roll; se paga el coste de apertura una vez, al activar el modelo, cuando el usuario no está
hablando. `AudioCapture::warm_up` (método con implementación por defecto) abre y cierra el dispositivo;
`CpalMicrophone` entrega a un sink que descarta, y `DictationUseCase::warm_up_capture` lo expone. El hilo de
dictado lo llama tras una carga correcta y **antes** de anunciar `models://loaded`, así que "activo" solo
aparece con el micrófono ya precalentado; un dispositivo que no se deja precalentar es un aviso, no un fallo
de sesión, porque cuesta una sílaba y no una sesión.
Además se reduce el frame de salida de la captura de 1024 a 256 muestras: lo que queda sin entregar al
detener el micrófono pasa de 64 ms a 16 ms. La prueba de la cola se reescribió como propiedad (nada se
pierde; la proporción se comprueba con la tolerancia del filtro), porque la anterior fijaba el tamaño del
frame y ocultaba justamente eso.
Medido en el dispositivo real y fijado con prueba: primer frame **653 ms** en frío frente a **122 ms**
precalentado.

L24 (petición del usuario, verbatim): «Implementa y optimiza el pipeline de captura de audio, detección de
voz/silencio, remuestreo a 16 kHz mono f32 y cierre de transcripción en Sonus para Push-to-Talk y escucha
activa, garantizando que no se recorten palabras ni frases al inicio o al final…» más «Actualiza Sonus para
que la inyección de texto no pase nunca por el portapapeles».
Entregado: (a) pre-roll de 300 ms en `domain/listening.rs` (búfer circular dimensionado al abrir, sin crecer,
que entrega lo hablado antes de que el detector notara la voz); (b) `VoicActivity` con dos umbrales (-45
dBFS abre, -50 cierra) y margen de 800 ms, de modo que una respiración no parte la frase; (c) el callback
de `cpal` ya no remuestrea ni asigna: toma un búfer reciclado de una lista, copia y lo entrega por un canal
acotado sin bloquear, y si no hay búfer libre descuenta y pierde el bloque en vez de bloquear el hilo de
audio; (d) hilo dedicado `sonus-capture` que hace mono, `rubato` a 16 kHz, pre-roll, VAD y entrega de
`AudioFrame`; (e) turnos explícitos en el puerto (`begin_turn`/`end_turn`) con acuse tras vaciar el
resampler, de modo que al soltar el atajo el cierre no espera silencio y el texto ya contiene la cola; el
estado emite `inserted` y vuelve a `idle`; (f) escucha activa: los momentos del detector viajan al hilo de
dictado y abren y cierran turnos solos, con selector en Ajustes y comando `set_listening_mode`; el
micrófono queda abierto mientras el modelo está cargado, que es lo que hace posible el pre-roll, y se cierra
al descargarlo.
Correcciones que las pruebas encontraron, no cosmética: la trama que cruzaba el umbral se entregaba **dos
veces** (una dentro del pre-roll y otra fuera); el uso de `finish` dejó el estado en `inserted` para siempre;
y la prueba de la cola fijaba el tamaño del bloque en vez de la propiedad «nada se pierde».
Portapapeles: la inyección escribe con eventos de teclado y nunca lo toca; se retiró el interruptor
"Portapapeles" de la consola de captura, que ya no describía nada real, y `CONTRACT.md` §1 lo exige con
verificación mecánica.
Evidencia: 123 pruebas (apagada) y 141 (con `asr-onnx`), clippy sin lints en ambas configuraciones, `fmt`
limpio, `svelte-check` 0/0, `npm run build` OK, `scripts/contract-check.sh` PASA.
Pendiente declarado: el VAD es de energía, no el `silero_vad.onnx` que el checkpoint trae; DirectML sigue sin
probarse para estos grafos.
