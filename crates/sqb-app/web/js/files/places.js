// What the user has chosen, and how to get from a path to the real file.

import { forget, remember } from "./memory.js";
import { FILES, OWN, firstPath, isInside, rootOf, split } from "./paths.js";
import { isFile, isFolder, notAllowed } from "./handles.js";

/** Paths of folders and single files, with their handles. Without one, it can only be
 * read, and what is written is downloaded. */
export const roots = new Map();
/** Those from earlier visits, which may need a permission first. */
export const sleeping = new Map();

export const isKnown = (path) => roots.has(path) || sleeping.has(path);

/** Whether a path is in a place that still waits for its permission. */
export const isSleeping = (path) => rootOf(path, roots) === undefined && rootOf(path, sleeping) !== undefined;

/** Whether files there are written by downloading them. */
export const isDownloaded = (path) => !roots.get(path) && !roots.get(rootOf(path, roots) ?? "");

/** Forgets the places from earlier visits that none of the paths are in. */
export const keepOnly = async (paths) => {
  for (const root of [...sleeping.keys()]) {
    if (paths.some((path) => isInside(path, root))) continue;
    sleeping.delete(root);
    await forget(root);
  }
};

export const folderAt = async (path, create = false) => {
  const root = rootOf(path, roots) ?? "";
  const place = roots.get(root);
  if (!isFolder(place)) throw notAllowed("The browser can't change this folder.");
  let folder = place;
  for (const name of path.slice(root.length).split("/").filter(Boolean)) {
    folder = await folder.getDirectoryHandle(name, { create });
  }
  return folder;
};

export const fileAt = async (path, create = false) => {
  const own = roots.get(path);
  if (isFile(own)) return own;
  const [folder, name] = split(path);
  return (await folderAt(folder)).getFileHandle(name, { create });
};

const isSame = async (a, b) => Boolean(a && a.kind === b.kind && (await a.isSameEntry(b)));

/** The path of something in a folder that is open already. */
const pathInside = async (handle) => {
  for (const [root, folder] of roots) {
    if (root === OWN || !isFolder(folder)) continue;
    const inside = await folder.resolve(handle);
    if (inside) return [root, ...inside].join("/");
  }
  return undefined;
};

/** A path for a file or folder with that name. There may be several with the same. */
export const pathFor = (kind, name, fits) => {
  const numbered = (count) => {
    if (kind === "directory") return count === 1 ? `/${name}` : `/${name} ${count}`;
    return count === 1 ? `${FILES}/${name}` : `${FILES}/${count}/${name}`;
  };
  return firstPath(numbered, (path) => path !== FILES && path !== OWN && fits(path));
};

/** Takes in something that was chosen. Its path is the same one each time. */
export const adopt = async (handle) => {
  const inside = await pathInside(handle);
  if (inside) return inside;
  const same = new Set();
  for (const [path, known] of [...roots, ...sleeping]) if (await isSame(known, handle)) same.add(path);
  const path = pathFor(handle.kind, handle.name, (path) => same.has(path) || !isKnown(path));
  roots.set(path, handle);
  sleeping.delete(path);
  await remember(path, handle);
  return path;
};
