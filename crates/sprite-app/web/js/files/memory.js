// The handles of files and folders, which are kept for the next visits.

const STORE = "places";

const finished = (request) =>
  new Promise((done, fail) => {
    request.onsuccess = () => done(request.result);
    request.onerror = () => fail(request.error);
  });

let database;

const openDatabase = () => {
  database ??= (() => {
    const request = indexedDB.open("sprite-places", 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    return finished(request);
  })();
  return database;
};

const store = async (mode) => (await openDatabase()).transaction(STORE, mode).objectStore(STORE);

export const remember = async (path, handle) => {
  try {
    await finished((await store("readwrite")).put(handle, path));
  } catch (error) {
    // It works until the page is closed, as in private windows.
    console.warn("This place can't be remembered:", error);
  }
};

export const forget = async (path) => {
  try {
    await finished((await store("readwrite")).delete(path));
  } catch {
    // Then there is nothing to forget.
  }
};

export const remembered = async () => {
  try {
    const places = await store("readonly");
    const [paths, handles] = await Promise.all([finished(places.getAllKeys()), finished(places.getAll())]);
    return paths.map((path, at) => [String(path), handles[at]]);
  } catch {
    return [];
  }
};
