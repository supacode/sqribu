// Changing the real files.

import { saveAs } from "./handing.js";
import { split } from "./paths.js";
import { fileAt, folderAt, isDownloaded, roots } from "./places.js";
import { isFile, nameOf, notAllowed, notFound } from "./handles.js";

/** What is at a path now. */
const kindOf = async (path) => {
  if (isFile(roots.get(path))) return "file";
  const [place, name] = split(path);
  const folder = await folderAt(place);
  const tries = [
    ["file", () => folder.getFileHandle(name)],
    ["directory", () => folder.getDirectoryHandle(name)],
  ];
  for (const [kind, get] of tries) {
    try {
      await get();
      return kind;
    } catch (error) {
      if (!["NotFoundError", "TypeMismatchError"].includes(nameOf(error))) throw error;
    }
  }
  return null;
};

const writeTo = async (handle, content) => {
  if ((await handle.queryPermission?.({ mode: "readwrite" })) === "prompt") {
    await handle.requestPermission?.({ mode: "readwrite" });
  }
  // It only takes the place of the old one once it is closed.
  const stream = await handle.createWritable();
  try {
    await stream.write(content);
    await stream.close();
  } catch (error) {
    await stream.abort().catch(() => {});
    throw error;
  }
};

/** Returns the file as it is then, if there is one. */
export const write = async (path, bytes) => {
  if (isDownloaded(path)) {
    saveAs(split(path)[1], new Blob([bytes], { type: "application/octet-stream" }));
    return null;
  }
  const handle = await fileAt(path, true);
  await writeTo(handle, bytes);
  return handle.getFile();
};

export const makeFolder = async (path) => {
  await folderAt(path, true);
};

export const remove = async (path) => {
  const own = roots.get(path);
  if (isFile(own)) {
    if (!own.remove) throw notAllowed("The browser can't delete this file.");
    await own.remove();
    roots.delete(path);
    return;
  }
  const [folder, name] = split(path);
  await (await folderAt(folder)).removeEntry(name, { recursive: true });
};

const copy = async (from, to, kind) => {
  if (kind === "file") return writeTo(await fileAt(to, true), await (await fileAt(from)).getFile());
  const source = await folderAt(from);
  await folderAt(to, true);
  for await (const [name, inner] of source.entries()) await copy(`${from}/${name}`, `${to}/${name}`, inner.kind);
};

/** For many systems, names that only differ in case are the same file. */
const isSameName = (a, b) => {
  const plain = (path) => path.normalize("NFC").toLowerCase();
  return plain(a) === plain(b);
};

/** Moves something by copying it, as not all browsers can do more. The old one goes
 * only once all of the new one is there. */
export const move = async (from, to) => {
  const kind = await kindOf(from);
  if (!kind) throw notFound(from);
  if (isSameName(from, to)) {
    const between = `${from}.${crypto.randomUUID().slice(0, 8)}`;
    await copy(from, between, kind);
    await remove(from);
    await copy(between, to, kind);
    return remove(between);
  }
  // Nothing of an older one with that name is to be mixed in.
  if (kind === "directory" && (await kindOf(to))) await remove(to);
  await copy(from, to, kind);
  await remove(from);
};
