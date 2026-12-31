// Files and folders that are dropped on the page.

import { take, takeFile } from "./taking.js";
import { isFolder } from "./handles.js";

const takeDropped = async (dropped) => {
  if (dropped instanceof File) return takeFile(dropped);
  if (!dropped) return null;
  if (isFolder(dropped)) await dropped.requestPermission?.({ mode: "readwrite" });
  return take(dropped);
};

export const onDrop = (tell) => {
  const drop = async (event) => {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    event.stopPropagation();
    // The rest of the page no longer has anything over it.
    document.querySelector("canvas")?.dispatchEvent(new DragEvent("dragleave"));
    // Has to be asked for before anything else happens.
    const items = [...event.dataTransfer.items].filter((item) => item.kind === "file");
    const all = items.map((item) => item.getAsFileSystemHandle?.() ?? Promise.resolve(item.getAsFile()));
    const places = [];
    for (const one of all) {
      try {
        const place = await takeDropped(await one);
        if (place) places.push(place);
      } catch (error) {
        console.warn("This could not be opened:", error);
      }
    }
    tell(places);
  };
  addEventListener("drop", drop, true);
};
