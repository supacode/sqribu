// How hard a pen is pressed down.

/** Tells it from 0 to 1 with each press and movement, or nothing if that is no pen. */
export const onPen = (tell) => {
  const look = (event) => {
    if (event.buttons) tell(event.pointerType === "pen" ? event.pressure : undefined);
  };
  // Before the app gets them.
  addEventListener("pointerdown", look, true);
  addEventListener("pointermove", look, true);
};
