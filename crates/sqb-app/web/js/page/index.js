// What the page does for the app next to showing it, for Rust.

import { saveAs, showInTab } from "../files/handing.js";

export { askForClipboard, onPaste } from "./clipboard.js";
export { isMac, useKeys } from "./keys.js";
export { hideNote, showNote } from "./note.js";
export { onPen } from "./pen.js";
export { showPrivacy } from "./privacy.js";

export const isFullscreen = () => document.fullscreenElement !== null;

export const setFullscreen = async (is) => {
  try {
    await (is ? document.documentElement.requestFullscreen() : document.exitFullscreen());
  } catch {
    // The browser does not want to.
  }
};

/** Shows a file in a tab of its own, or saves a copy of it. */
export const hand = (name, type, bytes, opens) => {
  // The bytes are only there until this returns.
  const blob = new Blob([bytes], { type });
  if (opens) showInTab(blob);
  else saveAs(name, blob);
};
