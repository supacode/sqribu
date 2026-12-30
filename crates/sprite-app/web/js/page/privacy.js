// Tells once that files are not uploaded.

import { find } from "./dom.js";

const SEEN = "sprite-privacy-seen";

const wasSeen = () => {
  try {
    return localStorage.getItem(SEEN) !== null;
  } catch {
    return false;
  }
};

const keepSeen = () => {
  try {
    localStorage.setItem(SEEN, "yes");
  } catch {
    // Then it comes again with the next visit.
  }
};

export const showPrivacy = (title, text, label) => {
  if (wasSeen()) return;
  const card = find("#privacy");
  find("#privacy h2").textContent = title;
  find("#privacy p").textContent = text;
  const button = find("#privacy button");
  button.textContent = label;
  button.onclick = () => {
    keepSeen();
    card.hidden = true;
    // The app only gets keys while it has the focus.
    find("#sprite").focus();
  };
  card.hidden = false;
};
