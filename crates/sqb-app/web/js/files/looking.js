// Finding out what there is.

import { OWN } from "./paths.js";
import { roots } from "./places.js";
import { isFolder, nameOf } from "./handles.js";

/** Folders that are not looked into. */
const SKIPPED = new Set(["node_modules"]);
const MOST_ENTRIES = 50000;
/** How many files to ask about at the same time. */
const AT_ONCE = 200;

const readFile = async (path, handle) => {
  try {
    return { path, file: await handle.getFile() };
  } catch {
    return null;
  }
};

/** Everything in a folder, the upper levels first in case there is too much. */
export const listed = async (path, top) => {
  const entries = [{ path, file: null }];
  const folders = [[path, top]];
  const files = [];
  for (const [place, folder] of folders) {
    if (entries.length + files.length >= MOST_ENTRIES) break;
    try {
      for await (const [name, inner] of folder.entries()) {
        const own = `${place}/${name}`;
        if (isFolder(inner)) {
          entries.push({ path: own, file: null });
          if (!name.startsWith(".") && !SKIPPED.has(name)) folders.push([own, inner]);
        } else {
          files.push([own, inner]);
        }
      }
    } catch (error) {
      // One that can't be read is shown as empty, but not if it is all there is.
      if (folder === top) throw error;
    }
  }
  for (let at = 0; at < files.length; at += AT_ONCE) {
    const some = await Promise.all(files.slice(at, at + AT_ONCE).map(([own, handle]) => readFile(own, handle)));
    entries.push(...some.filter((entry) => entry !== null));
  }
  return entries;
};

export const entriesOf = async (path, handle) =>
  isFolder(handle) ? listed(path, handle) : [{ path, file: await handle.getFile() }];

/** What is in all places that were chosen. Those that can't be read are left out. */
export const look = async () => {
  const found = [];
  for (const [root, handle] of roots) {
    if (!handle || root === OWN) continue;
    try {
      found.push({ root, entries: await entriesOf(root, handle) });
    } catch (error) {
      if (nameOf(error) === "NotFoundError") found.push({ root, entries: [] });
    }
  }
  return found;
};

/** What is in a file right away. Only this kind of request can do that. */
export const readNow = (file) => {
  const url = URL.createObjectURL(file);
  try {
    const request = new XMLHttpRequest();
    request.open("GET", url, false);
    // Keeps every byte as it is.
    request.overrideMimeType("text/plain; charset=x-user-defined");
    request.send();
    const bytes = Uint8Array.from(request.responseText, (sign) => sign.charCodeAt(0) & 0xff);
    return bytes.length === file.size ? bytes : undefined;
  } catch {
    return undefined;
  } finally {
    URL.revokeObjectURL(url);
  }
};
