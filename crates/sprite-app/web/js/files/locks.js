// Locks between pages, which end with them.

const heldElsewhere = new Set();

export const findLocks = async () => {
  try {
    for (const { name } of (await navigator.locks.query()).held ?? []) if (name) heldElsewhere.add(name);
  } catch {
    // Then pages do not know of each other.
  }
};

/** Holds a lock until the page is closed. `false` if another page has it. */
export const lock = (name) => {
  if (heldElsewhere.has(name)) return false;
  navigator.locks?.request(name, { ifAvailable: true }, (lock) => (lock ? new Promise(() => {}) : undefined));
  return true;
};
