//! What a guest has of avatars, kept by their browser until the next lobby: the
//! folders they have opened, which of them they were and what each had on. The
//! desktop has the folders themselves, and ~/.config/veron/avatar.json. It is
//! kept for each address, so a lobby with a new one each time finds nothing.
import type { Closet, Kept } from "../avatar/closet.ts";
import { Avatar } from "../avatar/mod.ts";

/** Where in localStorage it is what they were. */
const WORN = "avatar";
const AVATARS = "avatars";

/** What is kept of an avatar: its files, under its key. */
interface Folder {
  key: string;
  files: [name: string, bytes: Uint8Array<ArrayBuffer>][];
}
const done = <T>(request: IDBRequest<T>): Promise<T> =>
  new Promise((yes, no) => {
    request.onsuccess = () => yes(request.result);
    request.onerror = () => no(request.error);
  });
let base: Promise<IDBDatabase> | null = null;
function open(): Promise<IDBDatabase> {
  if (!base) {
    const request = indexedDB.open("veron", 1);
    request.onupgradeneeded = () => request.result.createObjectStore(AVATARS, { keyPath: "key" });
    base = done(request);
  }
  return base;
}
async function store(mode: IDBTransactionMode): Promise<IDBObjectStore> {
  return (await open()).transaction(AVATARS, mode).objectStore(AVATARS);
}
/** Have them be who they were the last time. */
export async function recall(closet: Closet): Promise<void> {
  const folders: Folder[] = await store("readonly").then((s) => done(s.getAll())).catch((e) => {
    console.error(e);
    return [];
  });
  for (const { files } of folders)
    try {
      closet.hang(await Avatar.open(files.map(([name, bytes]) => new File([bytes], name))));
    } catch (error) {
      console.error(error);
    }
  try {
    closet.recall(JSON.parse(localStorage.getItem(WORN) ?? "null"));
  } catch (error) {
    console.error(error);
  }
}
/** Keep one they have opened, instead of those it replaces. */
export async function keep(avatar: Avatar, instead: string[]): Promise<void> {
  const names = Object.keys(avatar.parts);
  const files = await Promise.all(
    names.map(async (n): Promise<Folder["files"][number]> => [n, await avatar.get(n)]),
  );
  const at = await store("readwrite");
  const all = [done(at.put({ key: avatar.key, files } satisfies Folder))];
  await Promise.all([...all, ...instead.map((key) => done(at.delete(key)))]);
}
/** Keep who they are and what they have on. */
export function note(kept: Kept): void {
  localStorage.setItem(WORN, JSON.stringify(kept));
}
