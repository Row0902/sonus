import "./styles.css";
import { listen } from "@tauri-apps/api/event";
import type { DictationLevelPayload, DictationStatePayload } from "./ipc";

const stateNode = document.querySelector<HTMLElement>("#hud-state");
const meterNode = document.querySelector<HTMLElement>("#hud-meter-fill");

// Terminal states the reader must hear; they match CONTRACT.md §7 verbatim.
const ANNOUNCED: Readonly<Record<DictationStatePayload["state"], string>> = {
  idle: "Sonus en espera",
  listening: "Sonus escuchando",
  transcribing: "Transcribiendo",
  inserted: "Texto insertado",
  error: "Sonus no pudo completar el dictado",
};

function renderState(payload: DictationStatePayload): void {
  if (stateNode) {
    stateNode.textContent = ANNOUNCED[payload.state];
  }
}

function renderLevel(payload: DictationLevelPayload): void {
  if (!meterNode) {
    return;
  }
  const percent = Math.round(Math.min(Math.max(payload.rms, 0), 1) * 100);
  meterNode.style.width = `${percent}%`;
}

async function bootstrap(): Promise<void> {
  await listen<DictationStatePayload>("dictation://state", (event) => renderState(event.payload));
  await listen<DictationLevelPayload>("dictation://level", (event) => renderLevel(event.payload));
}

void bootstrap();
