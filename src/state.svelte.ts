// Reactive state shared by both windows, written by backend events and commands.
// Svelte 5 runes live in `.svelte.ts` so the compiler treats these exports as reactive.
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import type {
  ListeningMode,
  DictationLevelPayload,
  DictationState,
  DownloadProgressPayload,
  HardwareProfilePayload,
  ModelLoadedPayload,
  InstalledModel,
  RepositoryInspection,
  TranscriptPayload,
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

/** Partial hypothesis shown by the HUD; cleared whenever a session starts or ends. */
export const transcript = $state<{ text: string; isFinal: boolean }>({
  text: "",
  isFinal: false,
});

export const hardware = $state<{ profile: HardwareProfilePayload | null }>({
  profile: null,
});

export const downloads = $state<{ entries: DownloadEntry[] }>({ entries: [] });

/** Models present on disk, as the backend reports them. */
export const inventory = $state<{ entries: InstalledModel[] }>({ entries: [] });

/** Result of the last inspection, or the failure that replaced it. */
export const inspection = $state<{
  value: RepositoryInspection | null;
  busy: boolean;
  error: string;
}>({ value: null, busy: false, error: "" });

/** Repository the engine was asked to load, which is the only one that can be called active. */
export const loaded = $state<{ repoId: string | null }>({ repoId: null });

export const behaviour = $state({
  autoEnter: true,
  cueTones: true,
  hideHudWhenIdle: true,
  /** How a turn opens and closes; mirrors `ListeningMode` in the backend. */
  listeningMode: "pushToTalk" as ListeningMode,
});

/** Chooses how turns open and close, and tells the dictation thread. */
export async function chooseListeningMode(mode: ListeningMode): Promise<void> {
  behaviour.listeningMode = mode;
  try {
    await invoke("set_listening_mode", { mode });
  } catch (error) {
    console.error("no se pudo cambiar el modo de escucha", error);
  }
}

/** Reads the installed models from the backend. */
export async function refreshInventory(): Promise<void> {
  try {
    inventory.entries = await invoke<InstalledModel[]>("installed_models");
  } catch (error) {
    inventory.entries = [];
    console.error("the inventory could not be read", error);
  }
}

/** Asks the backend for one repository's catalogue. */
export async function inspectRepository(repo: string): Promise<void> {
  inspection.busy = true;
  inspection.error = "";
  try {
    inspection.value = await invoke<RepositoryInspection>("inspect_repository", { repo });
  } catch (error) {
    inspection.value = null;
    inspection.error = String(error);
  } finally {
    inspection.busy = false;
  }
}

/** Downloads a repository and refreshes the inventory afterwards. */
export async function downloadRepository(repo: string): Promise<void> {
  inspection.busy = true;
  inspection.error = "";
  try {
    await invoke<number>("download_model", { repo });
    await refreshInventory();
  } catch (error) {
    inspection.error = String(error);
  } finally {
    inspection.busy = false;
  }
}

/** Asks the dictation thread to load an installed model.
 *
 * It only asks: the thread answers through `models://loaded`, because the interface cannot know
 * whether a session really came up. Setting the state here would be a guess shown as a fact. */
export async function activateModel(repo: string): Promise<void> {
  inspection.error = "";
  try {
    await invoke("activate_model", { repo });
  } catch (error) {
    inspection.error = String(error);
  }
}

/** Subscribes both windows to the backend events; the returned function detaches them. */
export async function beginStateStream(): Promise<() => void> {
  const detach = await Promise.all([
    listen<{ state: DictationState; message: string }>("dictation://state", (event) => {
      dictation.state = event.payload.state;
      dictation.message = event.payload.message;
      transcript.text = "";
      transcript.isFinal = false;
    }),
    listen<TranscriptPayload>("dictation://transcript", (event) => {
      transcript.text = event.payload.text;
      transcript.isFinal = event.payload.isFinal;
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
    listen<ModelLoadedPayload>("models://loaded", (event) => {
      if (event.payload.ok) {
        loaded.repoId = event.payload.repoId;
        inspection.error = "";
      } else {
        loaded.repoId = null;
        inspection.error = event.payload.error ?? "el modelo no se pudo cargar";
      }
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
