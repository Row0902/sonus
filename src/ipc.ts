// Typed mirror of the IPC payloads declared in CONTRACT.md §6.
// Keep this file in step with `src-tauri/src/commands/mod.rs`.

export type DictationState = "idle" | "listening" | "transcribing" | "inserted" | "error";

export interface DictationStatePayload {
  state: DictationState;
  message: string;
}

export interface DictationLevelPayload {
  rms: number;
}

export interface TranscriptPayload {
  text: string;
  isFinal: boolean;
}

export interface DownloadProgressPayload {
  repoId: string;
  file: string;
  bytesDone: number;
  bytesTotal: number;
}

export interface HardwareProfilePayload {
  cpuPhysical: number;
  cpuLogical: number;
  ramTotalMb: number;
  gpuClass: string;
  vramMb: number;
  backend: string;
}

export interface AsrPriorityPayload {
  repoId: string;
  score: number;
  reasons: string[];
}

/** Where a catalogue entry stands in the local inventory. */
export type ModelAvailability = "active" | "installed" | "available";

/** One line of the model manager list. */
export interface ModelEntry {
  readonly id: string;
  readonly name: string;
  readonly repoId: string;
  readonly quantization: string;
  readonly sizeMb: number;
  readonly traits: readonly string[];
  readonly availability: ModelAvailability;
}
