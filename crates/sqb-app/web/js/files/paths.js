// Rust knows files by paths. The first part of one stands for something that was chosen.

/** Where the app keeps its own files. */
export const OWN = "/Browser Storage";
/** What was chosen as a single file. The browser does not say where it is. */
export const FILES = "/Files";

export const isInside = (path, root) => path === root || path.startsWith(`${root}/`);

/** The folder and the name. */
export const split = (path) => {
  const at = path.lastIndexOf("/");
  return [path.slice(0, at), path.slice(at + 1)];
};

/** The place that a path is in, the innermost if there are several. */
export const rootOf = (path, places) =>
  [...places.keys()].filter((root) => isInside(path, root)).sort((a, b) => b.length - a.length)[0];

/** The first of `/name`, `/name 2` and so on that will do. */
export const firstPath = (candidate, fits) => {
  let count = 1;
  while (!fits(candidate(count))) count++;
  return candidate(count);
};
