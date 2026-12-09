// Reactive state shared by both windows, written only by backend events.
// Svelte 5 runes live in `.svelte.ts` so the compiler treats these exports as reactive.
import { emit, listen } from "@tauri-apps/api/event";
import type {
  DictationLevelPayload,
  DictationState,
  DownloadProgressPayload,
  HardwareProfilePayload,
} from "./ipc";

export interface DownloadEntry {
  readonly repoId: string;
  readonly file: string;
  readonly bytesDone: number;
  readonly bytesTotal: number;
}

export const dictation = $state<{ state: DictationState; message: string }>({
  state: "idle",
  message: "Sonus en espera",
});

export const level = $state<{ rms: number }>({ rms: 0 });

export const hardware = $state<{ profile: HardwareProfilePayload | null }>({
  profile: null,
});

export const downloads = $state<{ entries: DownloadEntry[] }>({ entries: [] });

/** Subscribes both windows to the backend events; the returned function detaches them. */
export async function beginStateStream(): Promise<() => void> {
  const detach = await Promise.all([
    listen<{ state: DictationState; message: string }>("dictation://state", (event) => {
      dictation.state = event.payload.state;
      dictation.message = event.payload.message;
    }),
    listen<DictationLevelPayload>("dictation://level", (event) => {
      level.rms = event.payload.rms;
    }),
    listen<HardwareProfilePayload>("hardware://profile", (event) => {
      hardware.profile = event.payload;
    }),
    listen<DownloadProgressPayload>("models://download-progress", (event) => {
      upsertDownload(event.payload);
    }),
  ]);

  return () => {
    for (const stop of detach) {
      stop();
    }
  };
}

/** Tells the backend a window is now listening, so cached state is replayed. */
export async function requestCachedState(): Promise<void> {
  await emit("sonus://frontend-ready");
}

/** Updates one download entry in place, so only its progress nodes change. */
function upsertDownload(payload: DownloadProgressPayload): void {
  const index = downloads.entries.findIndex(
    (entry) => entry.repoId === payload.repoId && entry.file === payload.file,
  );
  if (index === -1) {
    downloads.entries.push({ ...payload });
    return;
  }
  downloads.entries[index] = { ...payload };
}
