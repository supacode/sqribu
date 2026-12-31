// Files and folders of the browser, for Rust: those that the user has chosen, which stay
// where they are, and a private place for what belongs to the app itself.

import { moveFolder } from "./earlier.js";
import { findLocks } from "./locks.js";
import { listed } from "./looking.js";
import { remembered } from "./memory.js";
import { OWN } from "./paths.js";
import { roots, sleeping } from "./places.js";

export { makeFolder, move, remove, write } from "./changing.js";
export { choose } from "./choosing.js";
export { onDrop } from "./dropping.js";
export { lock } from "./locks.js";
export { look, readNow } from "./looking.js";
export { isSleeping, keepOnly } from "./places.js";
export { wake } from "./waking.js";

let unsaved = false;

/** Whether to ask before the page is closed. */
export const setUnsaved = (is) => {
  unsaved = is;
};

/** Makes the app's own files ready and finds out what earlier visits have chosen. */
export const start = async () => {
  addEventListener("beforeunload", (event) => {
    if (unsaved) event.preventDefault();
  });
  await findLocks();
  for (const [path, handle] of await remembered()) sleeping.set(path, handle);
  // Older versions of Safari have no way to write from here.
  if (!("createWritable" in FileSystemFileHandle.prototype)) return [];
  try {
    const root = await navigator.storage.getDirectory();
    const own = await root.getDirectoryHandle("sqb", { create: true });
    // What could not be copied is tried again the next time.
    await moveFolder(root, own).catch((error) => console.warn("Earlier files are not there yet:", error));
    roots.set(OWN, own);
    return await listed(OWN, own);
  } catch (error) {
    console.warn("Nothing can be kept in this browser:", error);
    return [];
  }
};
