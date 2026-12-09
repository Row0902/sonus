import "./styles.css";
import { listen } from "@tauri-apps/api/event";
import type { DictationStatePayload, HardwareProfilePayload } from "./ipc";

const stateNode = document.querySelector<HTMLElement>("#dictation-state");
const alertNode = document.querySelector<HTMLElement>("#dictation-alert");
const hardwareNode = document.querySelector<HTMLElement>("#hardware-summary");

function renderState(payload: DictationStatePayload): void {
  if (!stateNode) {
    return;
  }
  stateNode.textContent = payload.message;
  if (alertNode) {
    alertNode.textContent = payload.state === "error" ? payload.message : "";
  }
}

function renderHardware(profile: HardwareProfilePayload): void {
  if (!hardwareNode) {
    return;
  }
  const gpu = profile.vramMb > 0 ? `${profile.gpuClass} (${profile.vramMb} MB)` : profile.gpuClass;
  hardwareNode.textContent =
    `${profile.cpuPhysical} núcleos físicos, ${profile.cpuLogical} lógicos, ` +
    `${profile.ramTotalMb} MB de RAM, GPU ${gpu}, backend ${profile.backend}`;
}

async function bootstrap(): Promise<void> {
  await listen<DictationStatePayload>("dictation://state", (event) => renderState(event.payload));
  await listen<HardwareProfilePayload>("hardware://profile", (event) => renderHardware(event.payload));
}

void bootstrap();
