// What the app kept in this browser under its earlier name. It is brought along once.

const FOLDER = "sprite";
const DATABASE = "sprite-places";

/** The entry of a folder, or nothing if there is none. */
const there = async (get) => {
  try {
    return await get();
  } catch (error) {
    if (error.name === "NotFoundError") return undefined;
    throw error;
  }
};

/**
 * Leaves what is there already: it was copied before, if this could not finish. Files only
 * appear once they are complete.
 */
const copy = async (from, to) => {
  for await (const [name, entry] of from.entries()) {
    if (entry.kind === "directory") {
      await copy(entry, await to.getDirectoryHandle(name, { create: true }));
    } else if (!(await there(() => to.getFileHandle(name)))) {
      const data = await entry.getFile();
      const file = await to.getFileHandle(name, { create: true });
      try {
        const stream = await file.createWritable();
        await stream.write(data);
        await stream.close();
      } catch (error) {
        // An empty one would count as copied the next time.
        await to.removeEntry(name);
        throw error;
      }
    }
  }
};

/** Has to come before anything is read from the new folder. */
export const moveFolder = async (root, to) => {
  const from = await there(() => root.getDirectoryHandle(FOLDER));
  if (!from) return;
  await copy(from, to);
  await root.removeEntry(FOLDER, { recursive: true });
};

/** The handles from the earlier database, by their paths. */
export const earlierPlaces = async (store) => {
  const known = await indexedDB.databases?.();
  if (!known?.some(({ name }) => name === DATABASE)) return [];
  const database = await new Promise((done, fail) => {
    const request = indexedDB.open(DATABASE);
    request.onsuccess = () => done(request.result);
    request.onerror = () => fail(request.error);
  });
  try {
    if (!database.objectStoreNames.contains(store)) return [];
    const places = [];
    await new Promise((done, fail) => {
      const request = database.transaction(store).objectStore(store).openCursor();
      request.onerror = () => fail(request.error);
      request.onsuccess = () => {
        const cursor = request.result;
        if (!cursor) return done();
        places.push([cursor.key, cursor.value]);
        cursor.continue();
      };
    });
    return places;
  } finally {
    database.close();
  }
};

export const dropEarlierPlaces = () => {
  indexedDB.deleteDatabase(DATABASE);
};
