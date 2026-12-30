// Going on with places from earlier visits.

import { forget } from "./memory.js";
import { entriesOf } from "./looking.js";
import { rootOf } from "./paths.js";
import { roots, sleeping } from "./places.js";
import { isFile, nameOf } from "./handles.js";

const isAllowed = async (handle, asks) => {
  const wanted = { mode: "readwrite" };
  if ((await handle.queryPermission?.(wanted)) === "granted") return true;
  if (asks && (await handle.requestPermission?.(wanted)) === "granted") return true;
  // Looking at a file takes less.
  return isFile(handle) && (await handle.queryPermission?.({ mode: "read" })) === "granted";
};

/** Makes the places that paths are in usable again. Only what a click has led to may
 * ask the user for the permission. */
export const wake = async (paths, asks) => {
  const found = [];
  for (const root of new Set(paths.map((path) => rootOf(path, sleeping)))) {
    const handle = root && sleeping.get(root);
    if (!handle) continue;
    try {
      if (!(await isAllowed(handle, asks))) continue;
      const entries = await entriesOf(root, handle);
      roots.set(root, handle);
      sleeping.delete(root);
      found.push({ path: root, entries });
    } catch (error) {
      if (nameOf(error) !== "NotFoundError") continue;
      sleeping.delete(root);
      await forget(root);
    }
  }
  return found;
};
