// What comes from the clipboard: a picture with its kind, or a text.

const PICTURES = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/webp": "webp",
  "image/gif": "gif",
  "image/bmp": "bmp",
};

const tellPicture = async (tell, blob) => tell(PICTURES[blob.type], new Uint8Array(await blob.arrayBuffer()));
const tellText = (tell, text) => tell("", undefined, text);

/** Tells about pictures that are pasted. Text is taken care of elsewhere. Without
 * either, the app may still have something that was copied in it. */
export const onPaste = (tell) => {
  const paste = async ({ clipboardData }) => {
    if (!clipboardData || clipboardData.getData("text")) return;
    const file = [...clipboardData.items].find((item) => item.type in PICTURES)?.getAsFile();
    if (file) await tellPicture(tell, file);
    else tellText(tell, "");
  };
  addEventListener("paste", paste, true);
};

/** Asks for what is on the clipboard, about which the browser may ask the user. */
export const askForClipboard = async (tell) => {
  try {
    for (const item of await navigator.clipboard.read()) {
      const picture = item.types.find((type) => type in PICTURES);
      if (picture) return await tellPicture(tell, await item.getType(picture));
      if (item.types.includes("text/plain")) return tellText(tell, await (await item.getType("text/plain")).text());
    }
  } catch (error) {
    console.warn("The clipboard can't be read:", error);
  }
  tellText(tell, "");
};
