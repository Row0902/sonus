# CONTRACT — Sonus

Sonus is a global, offline voice-dictation desktop application. This contract governs every path in this
repository. A rule nothing executes is a wish with a citation, so every clause carries a level:

- **Enforced** — a command in this repository fails when the clause is broken.
- **Ratchet** — may only tighten; relaxing it needs a written decision in the Provenance block.
- **Judgement** — a named human decides; no command can.
- **Target** — a calibrated number, tracked, not yet checked by a command.

## 1. Purpose and irreversible effects

Sonus captures microphone audio locally, transcribes it on-device, and injects the transcript into the
window that already has focus. Audio never leaves the machine: no network request may carry captured audio
or transcript text. The only network use is fetching model metadata and weights from Hugging Face after an
explicit user action.

One effect survives the process: files written under the application data directory. The system clipboard
is never written — the transcript is typed into the focused window as key events, because a dictation that
left the user's clipboard replaced is an effect nobody asked for. Model files are written only to a
temporary path first and moved into place after the download completes and validates.

## 2. Toolchain and pins

Edition 2024, `rust-version = "1.100"` as the floor: the maintainer pinned the toolchain at Rust 1.100 or newer, and the installed one is 1.100.1. Every pin below was confirmed on 2026-12-09 against
`https://crates.io/api/v1/crates/<name>` and `https://registry.npmjs.org/<package>/latest`; a pin that was
not confirmed does not enter a manifest.

| Dependency | Pin | Registry state at verification |
| :--- | :--- | :--- |
| `tauri` / `tauri-build` | `2.13` / `2.8` | 2.13.0 / 2.8.0 |
| `tauri-plugin-global-shortcut` | `2.4` | 2.4.1 (3.0.0-alpha.3 is prerelease) |
| `tauri-plugin-store` | `2.5` | 2.5.1 |
| `tauri-plugin-notification` | `2.8` | 2.8.1 |
| `ort` | `=2.0.0-rc.15` | 2.0.0-rc.15; features `directml`, `download-binaries` exist |
| `parakeet-rs` | `0.5` | 0.5.0; requires `ort =2.0.0-rc.15` and `tokenizers ^0.23.2` |
| `tokenizers` | `0.23` | 0.23.2 |
| `sysinfo` | `0.40` | 0.40.5 |
| `windows` | `0.101` | 0.101.0 |
| `reqwest` | `0.13` with `native-tls` | 0.13.5; `default-tls` maps to rustls there |
| `futures-util` | `0.3` | 0.3.34 |
| `cpal` | `0.18` | 0.18.2 |
| `rubato` | `5.1` | 5.1.0 |
| `enigo` / `arboard` | `0.6` / `3.7` | 0.6.1 / 3.7.0 |
| `tokio` / `serde` / `thiserror` | `1` / `1` / `2` | 1.54.1 / 1.0.230 / 2.0.21 |
| `tailwindcss` / `@tailwindcss/vite` | `4.3.5` / `4.3.5` | 4.3.5 / 4.3.5 |
| `svelte` / `@sveltejs/vite-plugin-svelte` | `5.60` / `7.3` | 5.60.2 / 7.3.3 (peer: vite `^8`, svelte `^5.46.4`) |
| `svelte-check` | `4.7` | 4.7.9 |
| `@tauri-apps/api` / `@tauri-apps/cli` | `2.13` / `2.13` | 2.13.0 / 2.13.0 |
| `vite` / `typescript` | `8.4` / `6.0` | 8.4.2 / 6.0.3 (7.0.2 exists but `svelte-check` rejects it) |

`ort` and `parakeet-rs` are declared as optional dependencies behind the `asr-onnx` cargo feature, off by
default. Reason: `download-binaries` fetches ONNX Runtime during the build and the DirectML execution
provider is unproven until it is actually linked, so the feature stays off until the inference phase proves
it. `Cargo.lock` and `package-lock.json` are committed; the lockfile, not this table, is the resolving
authority at build time.

The Windows binary is built against the **dynamic** C runtime, and three mechanisms make that hold:

1. `vendor/static-vcruntime` replaces the `static_vcruntime` crate through `[patch.crates-io]`.
   `tauri-build` pulls that crate only to emit `/DEFAULTLIB:libcmt.lib`, which would force static CRT.
2. `.cargo/config.toml` sets `CFLAGS` and `CXXFLAGS` to `/MD`, because `esaxx-rs` (reached through
   `tokenizers`) calls `.static_crt(true)` in its own build script and would otherwise compile its C++
   with `/MT` regardless of the target.
3. No CRT `rustflags` are pinned: the toolchain default is already dynamic, and an empty override would
   only hide the decision.

The reason is not preference. `ort-sys`, fetched by `ort`'s `download-binaries`, ships prebuilt C++ objects
compiled with `/MD`, and they are not ours to rebuild. `esaxx-rs` insists on `/MT`. A binary cannot mix
both, so the objects that cannot be rebuilt win. Consequence, stated rather than hidden: a release bundle
needs the Visual C++ runtime on the target machine, which the Tauri Windows installer supplies.

## 3. Architecture invariants

1. `domain/` and `application/` never name an OS API, a platform crate (`windows`, `enigo`, `arboard`,
   `cpal`) or `tauri`. **Enforced** by `scripts/contract-check.sh`.
2. No `#[cfg(target_os = …)]` appears inside `domain/` or `application/`; platform selection exists only in
   `infrastructure/platform/mod.rs`. **Enforced** by the same script.
3. No `unwrap`, `expect` or `panic!` on a production path. **Enforced** by clippy restriction lints denied
   crate-wide; `#[cfg(test)]` modules are exempt by that cfg.
4. A port trait is added only when a second real implementation exists or is scheduled, and it lives in
   `domain/ports.rs` with no default body that hides platform behaviour.
5. The dictation flow runs on a thread it owns (`dictation_runtime`), because a device stream cannot move
   between threads; shared Tauri state holds only a command sender. Neither `domain` nor `application`
   spawns a thread or names the framework, so the flow stays testable with fakes.

## 4. Naming: declarative, unit-carrying, linear

1. A function or method is named by the domain question it answers or the effect it has, never by the
   mechanical step it performs: `restore_previous_clipboard_on_exit`,
   `select_lowest_latency_quantization_for`, `has_dedicated_gpu_above_vram_floor`. `process_`, `handle_`
   and `do_` prefixes, and `helper`, `util` or `misc` inside an identifier, are forbidden in `domain/` and
   `application/`. **Enforced** by `scripts/contract-check.sh` (L16).
2. A public signature carries a domain newtype for every unit or concept it passes — `SampleRateHz`,
   `RamMb`, `VramMb`, `RepoId`, `PhysicalCoreBudget` — never a loose number or string. Two units with
   different safe ranges never share one type, which is why RAM and VRAM are separate newtypes instead of a
   single `Megabytes`. **Judgement** (L17): a reviewer who reads the signature and still needs the comment
   names the newtype the author must introduce.
3. A use case reads top to bottom as prose: each step is a private function whose name states its
   conclusion, and that function holds the condition and its branch. A comment that only restates the name
   is deleted. **Judgement**.
4. A name that needs a comment to be understood is renamed instead. A deliberate exception carries
   `#[expect(…, reason = "…")]`, so the reason travels with the code.

## 5. Port contracts

| Port | Responsibility | Invariant |
| :--- | :--- | :--- |
| `HardwareProbe` | Report CPU topology, RAM, and GPU class | Returned `HardwareProfile` is immutable evidence; no caller re-probes to justify a different decision |
| `ModelHub` | List files for a `repo_id`, download with progress | Never writes outside the models directory; partial downloads never become visible as complete |
| `AsrEngine` | Stream `AudioFrame`s and emit `TranscriptionEvent`s | Never blocks the audio callback thread; unloading releases ONNX sessions deterministically |
| `AudioCapture` | Deliver 16 kHz mono `f32` frames | One active session; stop always releases the device; not `Send`, because a device stream is bound to the thread and COM apartment that opened it |
| `TextInjector` | Insert text into the focused window | Clipboard is restored on every exit path, including errors |
| `PlatformNotifier` | Announce state to the OS accessibility layer | Notification failure never aborts dictation |

## 6. IPC event schema

Payloads are serialized with `#[serde(rename_all = "camelCase")]`. Event names use a `kebab` domain prefix:

| Event | Payload | Consumer |
| :--- | :--- | :--- |
| `dictation://state` | `{ state, message }` where `state ∈ {idle, listening, transcribing, inserted, error}` | HUD live region |
| `dictation://level` | `{ rms: 0.0..=1.0 }`, throttled | HUD meter only |
| `dictation://transcript` | `{ text, isFinal }` | HUD partial line |

The interface talks to the backend through four commands, and each one is thin: validate, call one port,
translate the failure. A command never inspects the filesystem layout on its own; `model_directory_for`
in `domain/ports.rs` is the single answer to where a repository lives, so `models/<owner>/<name>` maps back
to exactly one id and a listing cannot invent a model.

| Command | Purpose | Failure it reports |
| :--- | :--- | :--- |
| `inspect_repository(repo)` | List the catalogue and what a download would cost | Unknown, private or unreachable repository |
| `download_model(repo)` | Fetch the needed files into the models directory, emitting progress | Transfer or move failure |
| `installed_models()` | List what is present on disk | Never: a missing directory lists as empty |
| `activate_model(repo)` | Ask the dictation thread to load an installed repository | Repository not on disk or malformed id |
| `models://download-progress` | `{ repoId, file, bytesDone, bytesTotal }` | Model manager, live region |
| `models://catalogue` | `{ repoId, variants }` | Model manager |
| `hardware://profile` | `{ cpuPhysical, cpuLogical, ramTotalMb, gpuClass, vramMb, backend }` | Settings view |
| `asr://priority` | `{ repoId, score, reasons }` | Model manager ordering |

`dictation://level` is never announced. Only `dictation://state` transitions and the completion or failure of
a download reach a live region.

## 7. Realtime ASR behaviour

Variant ordering is a pure function of `(ModelManifest, HardwareProfile)`, so it is testable without
hardware: streaming architectures outrank batch ones; a dedicated GPU with at least the VRAM floor prefers
`fp16`; CPU or integrated graphics prefer `int8`/`q8`, and `int4` when free RAM falls under its floor. The
winner is reported as `RealtimePriorityScore` with its reasons attached, never as a bare number.

Inference thread budget is derived from physical cores, never from logical ones, so a screen reader keeps a
core to itself. Silence is filtered by the light VAD before the encoder, and an idle engine unloads its
sessions after the configured idle window.

## 8. Accessibility acceptance criteria

- Structure is semantic HTML5 (`<main>`, `<nav>`, `<section>`, `<button>`, `<dialog>`, `<progress>`,
  `<fieldset>`, `<legend>`). No interactive element is a `div` or a `span`.
- Components are Svelte 5 single-file components mounted with `mount()`; shared state lives in runes
  (`state.svelte.ts`), and every list is a keyed `{#each … (key)}` block so an update replaces only the
  nodes that changed and never disturbs keyboard focus or the reader's cursor.
- Dictation state strings are exactly `Sonus escuchando`, `Transcribiendo` and `Texto insertado`, announced
  through `aria-live`. The HUD root carries `aria-live="polite"`; errors use `aria-live="assertive"`.
- Focus is always visible: a `focus-visible:outline-2` ring with contrast at or above the AA ratio, logical
  tab order, `Escape` closes the open dialog and cancels an active dictation, and no focus is trapped.
- Each section is its own view behind a hash route, and only the active view is rendered. Changing view moves
  focus to that view's heading and announces it once through a single polite region, so a reader never has to
  traverse screens it is not on.
- The HUD window declares `visible: false`, `focusable: false`, `decorations: false`, `transparent: true`,
  `alwaysOnTop: true` and `skipTaskbar: true`; it never takes focus from the window being dictated into, and it
  ignores cursor events so a click never lands on it by accident.
- The HUD is shown only for a live state. At rest it stays hidden unless the "keep visible at rest" preference
  is on, and when it is shown it sits centered horizontally at the top of the active monitor's work area, never
  outside it.
- Sample catalogue data may appear only behind `import.meta.env.DEV` and only with a visible `Vista previa`
  badge; a production build shows the real inventory or an empty state, never invented models, latencies,
  device brands or memory figures. **Judgement**.
- On Windows, state changes also raise a UI Automation notification event, and cue tones are optional.

## 9. Limits

| # | Limit | Value | Level | Checker |
| :--- | :--- | :--- | :--- | :--- |
| L1 | Layer violations in `domain/` and `application/` | 0 | Enforced | `scripts/contract-check.sh` |
| L2 | Clippy warnings with `-D warnings` | 0 | Enforced | `cargo clippy --all-targets -- -D warnings` |
| L3 | `unwrap`/`expect`/`panic!` outside tests | 0 | Enforced | clippy restriction lints |
| L4 | Frontend production build errors | 0 | Enforced | `npm run build` |
| L5 | HUD window `focusable` | `false` | Enforced | `scripts/contract-check.sh` |
| L6 | Nesting depth per function | 2 | Judgement | review by the maintainer |
| L7 | Audio frame format | 16 kHz, mono, `f32` | Enforced | `cpal_mic` tests: 48 kHz in, 16 kHz out, level preserved |
| L8 | Dedicated-GPU VRAM floor for `fp16` | 2048 MB | Enforced | unit test on `model_selector` |
| L9 | Free-RAM floor for `int4` | 4096 MB | Enforced | unit test on `model_selector` |
| L10 | Inference threads | 50–75 % of physical cores, min 1 | Enforced | unit test on the thread budget |
| L11 | Default idle unload | 10 minutes | Enforced | unit test on the settings default |
| L12 | Idle resident memory | < 25 MB | Target | measured manually, recorded in Provenance |
| L13 | Idle CPU | 0 % | Target | measured manually, recorded in Provenance |
| L14 | Tail latency after speech ends | < 200 ms | Target | measured manually, recorded in Provenance |
| L15 | Committed changes per review slice | ≈ 400 authored lines | Ratchet | `git diff --stat` before a commit |
| L16 | Mechanical verb prefixes or vague identifiers in a core function name | 0 | Enforced | `scripts/contract-check.sh` |
| L17 | Loose numbers or strings for a unit in a core public signature | 0 | Judgement | review by the maintainer |
| L18 | Interactive `div`/`span`, or Svelte 4 event syntax, in a component | 0 | Enforced | `scripts/contract-check.sh` |
| L19 | Svelte warnings | 0 | Enforced | `npm run check` (`svelte-check --fail-on-warnings`) |
| L20 | Formatting drift | 0 diffs | Enforced | `cargo fmt --check` |
| L21 | HUD hidden at rest | always, unless the preference keeps it | Enforced | `hud_window` policy tests |
| L22 | HUD inside the work area, top centered | always | Enforced | `hud_window` placement tests |

## 10. Exemptions

- `src-tauri/gen/` and `src-tauri/capabilities/` are generated or declarative artifacts: exempt from the
  layering rules by path, checked only for the HUD flag in L5.
- `#[cfg(test)]` modules are exempt from L3 by cfg, because a failing assertion is a test result.
- `scripts/` is tooling, not product code: exempt from L2 and L3.

## 11. Provenance

- Mode: **create**. Evidence used: empty repository with no manifest, Git initialised with no commits,
  `gh` authenticated as `Row0902`, Rust 1.100.1, Node 26.13.1.
- Accepted deviations from the original brief, each with its reason: `ort` moves from `2.0.0-rc.14` to
  `=2.0.0-rc.15` because `parakeet-rs 0.5.0` pins it exactly; `tokenizers` moves from `0.21` to `0.23`
  because `parakeet-rs` requires `^0.23.2`; `parakeet-rs` moves from `0.4.4` to `0.5`; `tauri-build` from
  `2.5` to `2.8`; `tauri-plugin-store` from `2.2` to `2.5`; `tauri-plugin-notification` from `2.2` to
  `2.8`; `sysinfo` from `0.33` to `0.40`; `windows` from `0.58` to `0.101`; `reqwest` from `0.12` to
  `0.13`; `cpal` from `0.15` to `0.18`; `rubato` from `0.16` to `5.1`; `arboard` from `3.4` to `3.7`.
- Not verified yet, and therefore not claimed: the existence of the `nemotron-3.5-asr-streaming-0.6b-onnx`
  Hugging Face repository, the `parakeet-rs` streaming API surface, and the DirectML execution provider
  actually linking. Each is proven or refuted in the inference phase, and this block is updated with the
  result.
- Resolved on 2026-12-09 by probing the Hub API: `nvidia/nemotron-3.5-asr-streaming-0.6b-onnx` answers
  `401` and does not exist as a public repository, while `nvidia/nemotron-3.5-asr-streaming-0.6b` answers
  `200`. The real ONNX checkpoint used as the reference manifest is
  `istupakov/parakeet-tdt-0.6b-v2-onnx`, whose catalogue returns ten files through
  `GET /api/models/{repo}?blobs=true` with `siblings[].rfilename` and `siblings[].size`. The
  `parakeet-rs` streaming API and the DirectML provider remain unverified.
- Toolchain floor raised to Rust 1.100 at the maintainer's request on 2026-12-09; the installed toolchain is
  1.100.1, so `rust-version` states 1.100 rather than the older 1.85 floor, and edition 2024 is fully
  supported there.
- Linking `asr-onnx` on 2026-12-09 took four attempts, each failing with its own linker error and each
  narrowing the cause: Tauri's `/MT` against `tokenizers`' `/MD` (`LNK2038`); `+crt-static` against
  `ort-sys`' prebuilt `/MD` objects; `load-dynamic` against the same objects, since the C API shim is
  still C++; and only the fourth, dynamic everywhere plus a cancelled static directive, linked. The
  decision is recorded above, and no attempt was abandoned silently.
- The ONNX runtime is **linked statically**: `ort`'s `download-binaries` package for the DirectML
  provider ships a 360 MB static library plus `DirectML.dll`, so the executable carries the runtime and
  only `DirectML.dll` travels beside it (`copy-dylibs`). A gated test, `the_onnx_runtime_this_build_linked
  _can_actually_load`, proves the artefact loads at run time, which a successful link alone cannot show.
- A download fetches **one** weight variant, not the repository. The live catalogue of
  `istupakov/parakeet-tdt-0.6b-v2-onnx` offers 652 MB of `int8` beside 2.4 GB of full precision, and the
  first rule would have fetched all of it. `files_to_download` keeps support files, the chosen variant,
  and ONNX graphs under one mebibyte, which is where preprocessors such as `nemo128.onnx` live.
- `reqwest` runs on `native-tls` (SChannel on Windows), not on its default rustls. Reason, found by
  linking: rustls' default provider `aws-lc-sys` builds C against the dynamic CRT and cannot coexist with
  the static CRT Tauri requires, while `tokenizers` needs the static CRT for its C++ objects. The OS stack
  also matches what a desktop user expects: the system certificate store and the system proxy.
- Audio adapter verified against the installed crates on 2026-12-09, not against memory: `cpal 0.18` takes
  `build_input_stream(config, data, error, timeout)`, delivers `config.sample_rate` as a plain `u32`, calls
  the error callback with `cpal::Error`, and its `Stream` is not `Send`, so the `AudioCapture` port dropped
  that bound; `rubato 5.1` replaced the slice API with `Fft::<f32>::new(rate_in, rate_out, chunk, channels,
  FixedSync::Input)` plus `process_into_buffer` over `audioadapter_buffers::direct::InterleavedSlice`, and its
  `fft_resampler` feature is on by default. A tail flush was required: without it the last few milliseconds
  of an utterance are dropped, and the first test caught exactly that.
- Interface implemented on 2026-12-09 from the maintainer's reference image: sidebar with `Alt + 1..4` section
  shortcuts, capture console with a canvas level meter (`aria-hidden`, driven by the real RMS event so it stays
  flat until capture exists), hardware cards bound to the live DXGI/`sysinfo` probe, model manager and settings.
  Numbers the app cannot measure yet (tail latency, idle RSS, active device name, CPU vendor) are stated as
  unmeasured instead of copied from the mockup.
- Skill audit on 2026-12-09, after the maintainer asked whether the global skills were in use. The index of
  `rust-skills` had been read, but not the individual rules; opening the five that bear on the delivered code
  produced four corrections: `ByteCount` replaced loose `u64` byte sizes (`api-newtype-safety`, and the
  bytes-versus-mebibytes confusion had already produced one compile error in the DXGI probe);
  `RuntimeManager` became `ResidentEngine` (`name-weasel-words`); a tautological test that restated
  `SAMPLE_RATE_HZ` was replaced by a property (`test-no-tautological`); and the `PartError` wrapper that only
  forwarded to `PortError::Hub` was deleted (`anti-over-abstraction`). `await_holding_lock` and
  `await_holding_refcell_ref` are now denied preemptively, and `cargo fmt --check` joined the gates as L20.
- `typescript` stays on 6.0.3 and not 7.0.2: `svelte-check 4.7.9`, the latest published version, declares
  the peer range `typescript ^5.0.0 || ^6.0.0`, so 7 would install only under a forced resolution. The
  checker is kept at its latest release and the compiler is held one major behind it, which is the
  documented exception to "latest stable everywhere".
- Frontend migrated from vanilla TypeScript to Svelte 5 (runes) on 2026-12-09 at the maintainer's
  request, with `tailwindcss 4.3.5` unchanged. `npm run build` now measures the Svelte-compiled bundle and
  `npm run check` measures component warnings (L19); `tsc --noEmit` was dropped from the gate because it
  cannot type-check single-file components without a second resolver, and `svelte-check` covers both
  `.ts` and `.svelte` sources.
