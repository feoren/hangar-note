// The small picture at a row or card of the list (ADR 0080). Its place is there from the start, so
// nothing moves when it arrives; it is fetched only once it comes near the visible part. It is
// decoration beside the title, so assistive technology passes it by, and a picture that cannot be
// read leaves the place empty.

import { useEffect, useRef, useState } from "react";

import { readNoteThumbnail, type NoteFolder } from "./api";
import { listPictures } from "./listPictures";

export interface PictureNote {
  folder: NoteFolder;
  folderKey: string;
  id: string;
  updatedAt: number | null;
  picture?: string | undefined;
}

export function NotePicture({ note, className }: { note: PictureNote; className: string }) {
  const { folder, folderKey, id, updatedAt, picture = "" } = note;
  const key = `${folderKey}/${id}/${picture}/${String(updatedAt)}`;
  const place = useRef<HTMLSpanElement>(null);
  // The last picture shown stays while a newer state of the same image is fetched.
  const [shown, setShown] = useState<{ picture: string; address: string | null } | null>(null);
  const scope = folder.path;

  useEffect(() => {
    const element = place.current;
    const show = (address: string | null) => {
      setShown({ picture, address });
    };
    const known = listPictures.known(key);
    if (element === null || known !== undefined) {
      if (known !== undefined) show(known);
      return;
    }
    let cancel: (() => void) | null = null;
    const want = () => {
      cancel ??= listPictures.want(
        { key, load: () => readNoteThumbnail({ path: scope }, id, picture) },
        show,
      );
    };
    if (typeof IntersectionObserver === "undefined") {
      want();
      return () => cancel?.();
    }
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.at(-1)?.isIntersecting === true) want();
        else {
          cancel?.();
          cancel = null;
        }
      },
      // The list or the board of cards scrolls, not the window, and a margin only counts from
      // what scrolls.
      { root: element.closest(".list-wrap, .paper-board"), rootMargin: "200px" },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
      cancel?.();
    };
  }, [key, scope, id, picture]);

  const address = shown?.picture === picture ? shown.address : null;
  return (
    <span ref={place} className={className} aria-hidden="true">
      {address !== null && <img src={address} alt="" draggable={false} />}
    </span>
  );
}
