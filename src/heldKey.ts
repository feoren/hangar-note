// A key that is still held down when it has done its work (ADR 0059): Enter runs a command and the
// focus goes back into the note, where the key's repeats would write one line after the other.

/**
 * Holds the repeats of `pressed` back from the whole window until the key is let go. It also ends
 * when the key comes down anew or the window loses the focus, because the release is not told to
 * this window then: a guard left behind would swallow a key pressed much later.
 */
export function swallowRepeats(pressed: Pick<KeyboardEvent, "key" | "code">): void {
  const same = (event: KeyboardEvent) =>
    pressed.code === "" ? event.key === pressed.key : event.code === pressed.code;
  const end = () => {
    window.removeEventListener("keydown", onDown, true);
    window.removeEventListener("keyup", onUp, true);
    window.removeEventListener("blur", end);
  };
  const onDown = (event: KeyboardEvent) => {
    if (!same(event)) return;
    if (!event.repeat) {
      end();
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  const onUp = (event: KeyboardEvent) => {
    if (same(event)) end();
  };
  window.addEventListener("keydown", onDown, true);
  window.addEventListener("keyup", onUp, true);
  // Without capture: only the blur of the window itself comes here, not that of an element.
  window.addEventListener("blur", end);
}
