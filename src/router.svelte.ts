// Hash-based routing, so keyboard history, deep links and Alt + digit all converge on one state.
export type RouteId = "estado" | "modelos" | "hardware" | "ajustes";

export interface Route {
  readonly id: RouteId;
  readonly label: string;
  readonly shortcut: string;
}

export const ROUTES: readonly Route[] = [
  { id: "estado", label: "Estado & Dictado", shortcut: "1" },
  { id: "modelos", label: "Modelos & Hugging Face", shortcut: "2" },
  { id: "hardware", label: "Hardware & Rendimiento", shortcut: "3" },
  { id: "ajustes", label: "Configuración Global", shortcut: "4" },
];

export const router = $state<{ current: RouteId }>({
  current: routeFromHash(window.location.hash),
});

/** Reads the route from a hash, falling back to the first view. */
export function routeFromHash(hash: string): RouteId {
  const candidate = hash.replace(/^#\/?/, "").split("?")[0] ?? "";
  return ROUTES.find((route) => route.id === candidate)?.id ?? "estado";
}

/** Subscribes to browser navigation; the returned function detaches the listener. */
export function startRouter(): () => void {
  const sync = (): void => {
    router.current = routeFromHash(window.location.hash);
  };
  window.addEventListener("hashchange", sync);
  return () => window.removeEventListener("hashchange", sync);
}

/** Navigates to a view. */
export function goTo(id: RouteId): void {
  window.location.hash = `#/${id}`;
}

/** Returns the label of the current view, for the live region and the window title. */
export function currentLabel(): string {
  return ROUTES.find((route) => route.id === router.current)?.label ?? "Estado & Dictado";
}
