// Asking the user for files and folders.

import { FILES, OWN, rootOf, split } from "./paths.js";
import { folderAt, roots } from "./places.js";
import { take, takeFile, takeFolder } from "./taking.js";
import { nameOf } from "./handles.js";

const withDots = ({ extensions }) => extensions.map((extension) => `.${extension}`);

/** Asks with the field for files that all browsers have. */
const askWithField = (wanted, filters) =>
  new Promise((done) => {
    const field = document.createElement("input");
    field.type = "file";
    field.multiple = wanted === "files";
    field.webkitdirectory = wanted === "folder";
    if (wanted !== "folder") field.accept = filters.flatMap(withDots).join(",");
    field.style.display = "none";
    document.body.append(field);
    const end = (files) => {
      field.remove();
      done(wanted === "folder" ? takeFolder(files) : files.map(takeFile));
    };
    field.addEventListener("change", () => end([...(field.files ?? [])]));
    field.addEventListener("cancel", () => end([]));
    field.click();
  });

/** Whether the windows of the browser take it. They refuse to open because of any other. */
const isAllowed = (ending) => /^\.[a-z\d+.]{0,14}[a-z\d+]$/i.test(ending);

/**
 * The kinds of files, starting with the one that the name has. What is not allowed can
 * still be chosen among all files.
 */
const typesFor = (filters, name) => {
  const own = `.${name.split(".").pop()?.toLowerCase()}`;
  const fits = (filter) => Number(withDots(filter).includes(own));
  return filters
    .toSorted((a, b) => fits(b) - fits(a))
    .map((filter) => ({ kind: filter.name, endings: withDots(filter).filter(isAllowed) }))
    .filter(({ endings }) => endings.length > 0)
    .map(({ kind, endings }) => ({ description: kind, accept: { "application/octet-stream": endings } }));
};

/** The windows of the browser, or `undefined` if it has none for that. */
const pickerFor = (wanted, name, filters) => {
  const { showDirectoryPicker, showOpenFilePicker, showSaveFilePicker } = window;
  const types = typesFor(filters, name);

  if (wanted === "folder") {
    return showDirectoryPicker && (async (start) => [await showDirectoryPicker({ mode: "readwrite", ...start })]);
  }
  if (wanted === "save") {
    return showSaveFilePicker && (async (start) => [await showSaveFilePicker({ suggestedName: name, types, ...start })]);
  }
  // Without the one for saving, a file could be opened but not written.
  return showOpenFilePicker && showSaveFilePicker && ((start) => showOpenFilePicker({ multiple: wanted === "files", types, ...start }));
};

/** The folder to start in, if it is one that the user knows. */
const startIn = async (folder) => {
  if (rootOf(folder, roots) === OWN) return {};
  try {
    return { startIn: await folderAt(folder) };
  } catch {
    return {};
  }
};

/** Has the user choose. Returns nothing if that was cancelled. */
export const choose = async (wanted, name, folder, filters) => {
  const kinds = JSON.parse(filters);
  const pick = pickerFor(wanted, name, kinds);
  if (!pick && wanted === "save") {
    // It will be downloaded.
    const path = `${FILES}/${split(`/${name}`)[1]}`;
    if (!roots.has(path)) roots.set(path, null);
    return [{ path, entries: [] }];
  }
  if (!pick) return askWithField(wanted, kinds);

  const places = [];
  try {
    for (const handle of await pick(await startIn(folder))) places.push(await take(handle));
  } catch (error) {
    if (nameOf(error) === "AbortError") return [];
    throw error;
  }
  // The browser has made a new file already, but nobody has written it.
  if (wanted === "save") places[0].entries = places[0].entries.filter(({ file }) => !file || file.size > 0);
  return places;
};
