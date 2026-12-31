// Handing files over to the browser.

/** How long the browser may take to fetch it. */
const PATIENCE = 60000;

const follow = (blob, change) => {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  change(link);
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), PATIENCE);
};

/** Saves it in the folder for downloads. */
export const saveAs = (name, blob) => follow(blob, (link) => (link.download = name));

/** Shows it in a tab of its own. */
export const showInTab = (blob) =>
  follow(blob, (link) => {
    link.target = "_blank";
    link.rel = "noopener";
  });
