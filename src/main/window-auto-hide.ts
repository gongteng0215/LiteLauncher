import { BrowserWindow } from "electron";

const autoHideSuspendedState = new WeakMap<BrowserWindow, Set<string | symbol>>();

export function isWindowAutoHideSuspended(window: BrowserWindow): boolean {
  return (autoHideSuspendedState.get(window)?.size ?? 0) > 0;
}

export function setWindowAutoHideSuspended(
  window: BrowserWindow,
  suspended: boolean,
  source: string | symbol = "renderer"
): boolean {
  if (window.isDestroyed()) {
    return false;
  }

  let sources = autoHideSuspendedState.get(window);
  if (suspended) {
    if (!sources) {
      sources = new Set();
      autoHideSuspendedState.set(window, sources);
    }
    sources.add(source);
  } else {
    sources?.delete(source);
    if (sources?.size === 0) autoHideSuspendedState.delete(window);
  }
  return true;
}

/** Each dialog owns a separate lease, including overlapping dialogs of one kind. */
export function acquireWindowAutoHideSuspension(window: BrowserWindow): () => void {
  const source = Symbol("native-dialog");
  setWindowAutoHideSuspended(window, true, source);
  let released = false;
  return () => {
    if (released) return;
    released = true;
    setWindowAutoHideSuspended(window, false, source);
  };
}
