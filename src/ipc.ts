// Typed mirror of the IPC payloads declared in CONTRACT.md §6.
// Keep this file in step with `src-tauri/src/commands/mod.rs`.

/** How a dictation turn opens and closes; mirrors the backend enum. */
export type ListeningMode = "pushToTalk" | "activeListening";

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

/** One file offered by a repository. */
export interface RepositoryFile {
  readonly name: string;
  readonly sizeBytes: number;
  readonly needed: boolean;
}

/** What `inspect_repository` answers. */
export interface RepositoryInspection {
  readonly repoId: string;
  readonly architecture: string;
  readonly quantization: string;
  readonly files: readonly RepositoryFile[];
  readonly downloadBytes: number;
  readonly supported: boolean;
  readonly problem: string | null;
}

/** What `models://loaded` reports after an activation attempt. */
export interface ModelLoadedPayload {
  readonly repoId: string;
  readonly ok: boolean;
  readonly error: string | null;
}

/** What `installed_models` answers. */
export interface InstalledModel {
  readonly repoId: string;
  readonly sizeMb: number;
  readonly hasOnnx: boolean;
}
