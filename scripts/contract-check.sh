#!/usr/bin/env bash
# Contract checker for Sonus. Fails the build when a clause of CONTRACT.md is broken.
# Checked clauses: L1 (layer isolation), L5 (HUD is not focusable), L16 (declarative naming),
# L18 (semantic frontend controls).
set -uo pipefail

root="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
cd "$root" || exit 2

failures=0
fail() {
    printf 'FAIL: %s\n' "$1" >&2
    failures=$((failures + 1))
}

core_dirs=()
for d in src-tauri/src/domain src-tauri/src/application; do
    [ -d "$d" ] && core_dirs+=("$d")
done

if [ ${#core_dirs[@]} -gt 0 ]; then
    # L1: no OS API, no platform crate and no tauri inside the core layers.
    if grep -rnE '^[[:space:]]*(pub[[:space:]]+)?use[[:space:]]+(windows|enigo|arboard|cpal|tauri)(::|;)' "${core_dirs[@]}" >/tmp/sonus-layer.out 2>/dev/null; then
        fail "L1: platform crate imported in a core layer"
        cat /tmp/sonus-layer.out >&2
    fi
    if grep -rnE '(windows|enigo|arboard|cpal|tauri)::' "${core_dirs[@]}" >/tmp/sonus-layer2.out 2>/dev/null; then
        fail "L1: platform path used in a core layer"
        cat /tmp/sonus-layer2.out >&2
    fi

    # L1: platform selection belongs to infrastructure/platform/mod.rs only.
    if grep -rn 'cfg(target_os' "${core_dirs[@]}" >/tmp/sonus-cfg.out 2>/dev/null; then
        fail "L1: cfg(target_os) inside a core layer"
        cat /tmp/sonus-cfg.out >&2
    fi

    # L16: a core function is named for the intent it answers, not the step it performs.
    if grep -rnE 'fn[[:space:]]+(process|handle|do)_[a-z_]' "${core_dirs[@]}" >/tmp/sonus-name.out 2>/dev/null; then
        fail "L16: mechanical verb prefix in a core function name"
        cat /tmp/sonus-name.out >&2
    fi
    if grep -rnE 'fn[[:space:]]+[a-z0-9_]*(helper|util|misc)[a-z0-9_]*' "${core_dirs[@]}" >/tmp/sonus-name2.out 2>/dev/null; then
        fail "L16: vague identifier in a core function name"
        cat /tmp/sonus-name2.out >&2
    fi
fi

# L5: the HUD window must never take focus.
conf="src-tauri/tauri.conf.json"
if [ -f "$conf" ]; then
    if ! node -e '
const fs = require("fs");
const conf = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const wins = (conf.app && conf.app.windows) || [];
const hud = wins.find((w) => w && w.label === "hud");
if (!hud) { console.error("no hud window declared"); process.exit(1); }
if (hud.focusable !== false) { console.error("hud window focusable must be false"); process.exit(1); }
process.exit(0);
' "$conf"; then
        fail "L5: HUD window is missing or focusable"
    fi
fi

if [ -d src ]; then
    # L18: an interactive element is a real control, never a styled div or span.
    if grep -rnE '<(div|span)[^>]*(onclick|onkeydown|onkeyup|role="button")' --include='*.svelte' src >/tmp/sonus-a11y.out 2>/dev/null; then
        fail "L18: interactive div/span instead of a semantic control"
        cat /tmp/sonus-a11y.out >&2
    fi
    # L18: Svelte 5 uses property syntax; the Svelte 4 directive is rejected.
    if grep -rnE 'on:(click|keydown|keyup|input|change)=' --include='*.svelte' src >/tmp/sonus-svelte4.out 2>/dev/null; then
        fail "L18: Svelte 4 event directive found; use the Svelte 5 property syntax"
        cat /tmp/sonus-svelte4.out >&2
    fi
fi

# The clipboard belongs to the user: injection types the transcript, it never pastes. (CONTRACT.md §1)
if grep -rnE 'arboard|set_text\(' src-tauri/src --include=*.rs >/tmp/sonus-clipboard.out 2>/dev/null; then
    fail "the app must not write the system clipboard (CONTRACT.md §1)"
    cat /tmp/sonus-clipboard.out >&2
fi

if [ "$failures" -ne 0 ]; then
    printf 'contract check failed with %d violation(s)\n' "$failures" >&2
    exit 1
fi
printf 'contract check passed\n'
