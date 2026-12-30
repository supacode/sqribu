// What the page shows instead of the app.

import { find } from "./dom.js";

export const showNote = (title, text, button) => {
  document.title = title;
  find("#note h1").textContent = title;
  find("#note p").textContent = text;
  const again = find("#note button");
  again.textContent = button;
  again.onclick = () => location.reload();
  again.hidden = false;
  find("#note").hidden = false;
  find("#sprite").style.visibility = "hidden";
  find("#privacy").hidden = true;
};

export const hideNote = () => {
  find("#note").hidden = true;
};
