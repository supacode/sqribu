// Taking in what was chosen or dropped, with or without a handle.

import { split } from "./paths.js";
import { adopt, isKnown, pathFor, roots } from "./places.js";
import { entriesOf } from "./looking.js";

export const take = async (handle) => {
  const path = await adopt(handle);
  return { path, entries: await entriesOf(path, handle) };
};

/** What tells files without a handle apart, by their paths. */
const stamps = new Map();

export const takeFile = (file) => {
  const stamp = `${file.size} ${file.lastModified}`;
  const path = pathFor("file", file.name, (path) => !isKnown(path) || stamps.get(path) === stamp);
  roots.set(path, null);
  stamps.set(path, stamp);
  return { path, entries: [{ path, file }] };
};

/** The folders between a file and the root. */
const foldersTo = (path, root) => {
  const [folder] = split(path);
  return folder.length > root.length ? [...foldersTo(folder, root), folder] : [];
};

/** All files of a folder, which know the way to them. */
export const takeFolder = (files) => {
  if (!files.length) return [];
  const name = files[0].webkitRelativePath.split("/")[0];
  const root = pathFor("directory", name, (path) => !isKnown(path));
  roots.set(root, null);
  const inside = files.map((file) => ({ path: root + file.webkitRelativePath.slice(name.length), file }));
  const folders = new Set([root, ...inside.flatMap(({ path }) => foldersTo(path, root))]);
  return [{ path: root, entries: [...[...folders].map((path) => ({ path, file: null })), ...inside] }];
};
