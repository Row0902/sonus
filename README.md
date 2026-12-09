# Sonus

Global, fully offline voice dictation for Windows 11 — push-to-talk and toggle — built to be driven
entirely from the keyboard and from a screen reader.

Sonus is inspired by FUTO Voice Input. The interface is written in Svelte 5 with runes and Tailwind CSS 4,
under a Tauri v2 shell. Audio never leaves the machine: recognition runs on-device through
ONNX Runtime, and the only network access is fetching model weights from Hugging Face after you ask for it.

## Status

Under construction, phase by phase. `CONTRACT.md` is the normative document: it holds the architecture
invariants, the port contracts, the IPC schema and the limits that a command enforces.

| Phase | Scope | Gate |
| :--- | :--- | :--- |
| 1 | Engineering contract, repository, dependency audit | `scripts/contract-check.sh` |
| 2 | Tauri v2 + Vite + Tailwind scaffolding, domain ports, platform adapters | `cargo check`, `npm run build` |
| 3 | Hugging Face client and the real-time model-priority heuristic | `cargo test` |
| 4 | Audio pipeline, ONNX inference, text injection | `cargo test` |
| 5 | Accessible UI (WCAG AA) and final verification | `cargo clippy -- -D warnings` |

## Requirements

- Rust 1.100 or newer, edition 2024
- Node.js 22 or newer
- Windows 11 with WebView2 (Linux and macOS adapters exist as structure only)

## Development

```bash
npm install
npm run tauri dev      # run the desktop application
npm run build          # build the frontend (Svelte 5 + Vite)
npm run check          # svelte-check: types and component warnings
npm run contract       # enforce the layering and HUD rules
cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test
```

The frontend is Svelte 5 (runes, keyed `{#each}` blocks) compiled by Vite; shared reactive state lives in
`src/state.svelte.ts` so updates touch only the nodes that changed and never disturb keyboard focus.

## Architecture

Hexagonal, with three layers that only point inward:

```
src-tauri/src/
  domain/          pure types and port traits; no OS, no framework
  application/     use cases: model selection, runtime lifecycle, dictation flow
  infrastructure/  adapters: platform (DXGI/UIA), Hugging Face, ONNX, audio, injection
  commands/        Tauri IPC surface
```

`infrastructure/platform/mod.rs` is the only place that selects an adapter by
`#[cfg(target_os = …)]`. Windows is complete; `linux.rs` and `macos.rs` hold the structure their
implementations will fill in, so the domain and application layers stay untouched when they arrive.

Model weights live under `app_data_dir()/models/`
(`%APPDATA%\dev.rowellurbaezreyes.sonus\models\` on Windows) and are never committed.

## Accessibility

- Strict semantic HTML: landmarks, native controls, no fake interactive `div`.
- Dictation state announced through `aria-live` regions with fixed wording:
  `Sonus escuchando`, `Transcribiendo`, `Texto insertado`.
- On Windows, state changes also raise a UI Automation notification for NVDA and Narrator, and the cue
  tones are optional.
- The floating HUD declares `focusable: false`, so it never takes focus from the window being dictated into.
- Full keyboard operation: visible focus rings, logical tab order, `Escape` closes dialogs and cancels
  dictation.

## Dependencies

Every version in `src-tauri/Cargo.toml` and `package.json` was confirmed against crates.io and the npm
registry before it was pinned; `CONTRACT.md` §2 records the audit and the reason for each correction.
`ort` and `parakeet-rs` sit behind the off-by-default `asr-onnx` feature until the inference phase proves
the ONNX runtime and the DirectML provider actually link.

## License

MIT.
