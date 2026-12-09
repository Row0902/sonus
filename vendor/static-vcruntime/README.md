# static_vcruntime (stub)

This directory replaces the `static_vcruntime` crate through `[patch.crates-io]` in
`src-tauri/Cargo.toml`.

`tauri-build` depends on that crate only so its build script can emit
`/NODEFAULTLIB:…` plus `/DEFAULTLIB:libcmt.lib`, which forces the **static** C runtime into every
Tauri binary on Windows.

That is incompatible with two dependencies this project needs:

- `ort-sys` ships prebuilt C++ objects compiled against the **dynamic** runtime (`/MD`), and they
  cannot be rebuilt locally while `download-binaries` fetches them.
- `tokenizers` brings C++ that `cc` builds with whatever runtime the target advertises.

Linking both kinds into one binary fails with `LNK2038` (runtime mismatch), `LNK2005` (duplicate
symbols) or `LNK2001` (`__chkstk`, `_DllMainCRTStartup`) depending on which side wins. No
combination of `+crt-static` and link-arg overrides resolves it, because the prebuilt objects are
not ours to change.

The stub keeps the API surface (`metabuild`) and emits nothing, so the whole binary uses the
dynamic runtime consistently.

Consequence, recorded in `CONTRACT.md`: a release bundle needs the Visual C++ runtime on the target
machine, which the Tauri Windows installer supplies. Remove this patch if `ort-sys` ever ships
static-runtime binaries.
