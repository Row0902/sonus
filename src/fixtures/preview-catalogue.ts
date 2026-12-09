// Sample catalogue shown only while the Rust side has no inspection command yet.
// The UI labels it as preview data; it disappears as soon as the backend reports entries.
import type { ModelEntry } from "../ipc";

export const PREVIEW_CATALOGUE: readonly ModelEntry[] = [
  {
    id: "nvidia-nemotron-streaming-int4",
    name: "NVIDIA Nemotron 3.5 ASR Streaming 0.6B",
    repoId: "onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4",
    quantization: "INT4",
    sizeMb: 420,
    traits: ["Streaming", "CPU Ryzen optimizado", "Español + Inglés"],
    availability: "active",
  },
  {
    id: "nvidia-parakeet-tdt-v3-int8",
    name: "NVIDIA Parakeet TDT 0.6B v3",
    repoId: "istupakov/parakeet-tdt-0.6b-v3-onnx",
    quantization: "INT8",
    sizeMb: 580,
    traits: ["Baja latencia", "Multilingüe"],
    availability: "installed",
  },
  {
    id: "whisper-large-v3-turbo-int8",
    name: "Whisper Large v3 Turbo",
    repoId: "onnx-community/whisper-large-v3-turbo-onnx",
    quantization: "INT8 ONNX",
    sizeMb: 820,
    traits: ["Alta precisión"],
    availability: "available",
  },
];
