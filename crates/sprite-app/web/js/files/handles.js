// What a handle of the browser is, and the errors that come with them.

export const isFolder = (handle) => handle?.kind === "directory";

export const isFile = (handle) => handle?.kind === "file";

/** The name of an error of the browser. */
export const nameOf = (error) => (error instanceof Error ? error.name : "");

export const notFound = (path) => new DOMException(`${path} is not there.`, "NotFoundError");

export const notAllowed = (text) => new DOMException(text, "NotAllowedError");
