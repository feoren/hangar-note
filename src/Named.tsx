import { useT, type MessageKey } from "./i18n";

/**
 * A sentence with a name from outside in the place of `{name}`, in a <bdi>: a name that reads
 * right to left cannot reorder the words around it, which say where a note goes.
 */
export function Named({ text, name }: { text: MessageKey; name: string }) {
  const [before = "", after = ""] = useT()(text).split("{name}");
  return (
    <>
      {before}
      <bdi>{name}</bdi>
      {after}
    </>
  );
}
