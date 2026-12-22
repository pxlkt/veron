//! The worker that reads models for src/avatar/mod.ts.
import type { Answer, Bytes } from "./mod.ts";
import { read } from "./model.ts";

const scope = self as unknown as {
  onmessage: (e: MessageEvent<{ id: number; bytes: Bytes }>) => void;
  postMessage(answer: Answer, moved: Transferable[]): void;
};
scope.onmessage = ({ data: { id, bytes } }) => {
  try {
    const model = read(bytes);
    const moved = model.parts.flatMap((p) => [p.corners.buffer, p.rest.buffer, p.indices.buffer]);
    scope.postMessage({ id, model }, moved);
  } catch (e) {
    scope.postMessage({ id, trouble: (e as Error).message }, []);
  }
};
