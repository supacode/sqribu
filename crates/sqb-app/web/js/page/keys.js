// Which keys are for the app, and which for the browser.

export const isMac = () => /Mac|iPhone|iPad/.test(navigator.platform);

/** Copying and pasting come as events of their own, and nobody should lose the way to
 * reload the page or to look into it. */
const isForBrowser = (event) => {
  if (event.code === "F5" || event.code === "F12") return true;
  if (!(isMac() ? event.metaKey : event.ctrlKey)) return false;
  if (event.shiftKey) return ["KeyR", "KeyJ"].includes(event.code);
  if (event.altKey) return event.code === "KeyJ";
  return ["KeyC", "KeyV", "KeyX", "KeyL"].includes(event.code) || /^Digit[1-9]$/.test(event.code);
};

/** Whether keys with Alt are for a sign of the keyboard, which is being typed. */
const isTyping = (event) => {
  if (event.getModifierState("AltGraph")) return true;
  return event.altKey && !event.ctrlKey && !event.metaKey && document.activeElement?.tagName === "INPUT";
};

/** Keeps the browser from doing things for keys and the wheel that are for the app. */
export const useKeys = () => {
  const keep = (event) => {
    const isCommand = event.metaKey || event.ctrlKey || event.altKey || /^F\d+$/.test(event.code);
    if (isCommand && !isForBrowser(event) && !isTyping(event)) event.preventDefault();
  };
  addEventListener("keydown", keep, true);
  addEventListener("wheel", (event) => event.ctrlKey && event.preventDefault(), { passive: false });
};
