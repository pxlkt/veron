//! A browser of its own, out of sight, with one page.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export interface Browser {
  /** What a script in the page comes to. */
  run<T>(script: string): Promise<T>;
  /** Choose this folder in one of the page's inputs. */
  choose(input: string, folder: string): Promise<void>;
  /** A picture of the page. */
  shot(): Promise<Buffer>;
  close(): Promise<void>;
}
export async function browse(url: string, flags: string[] = []): Promise<Browser> {
  const profile = mkdtempSync(join(tmpdir(), "veron-parity-"));
  const chrome = Bun.spawn(
    [
      "google-chrome-stable",
      "--headless=new",
      `--user-data-dir=${profile}`,
      "--remote-debugging-port=0",
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-background-networking",
      "--force-color-profile=srgb",
      ...flags,
      "about:blank",
    ],
    // It has a socket there, whose path may not be long.
    { stdout: "ignore", stderr: "pipe", env: { ...process.env, TMPDIR: "/tmp" } },
  );
  const close = async () => {
    chrome.kill();
    await chrome.exited;
    rmSync(profile, { recursive: true, force: true });
  };
  try {
    // It says where it listens.
    let said = "";
    for await (const part of chrome.stderr) {
      said += new TextDecoder().decode(part);
      if (/ws:\/\/\S+/.test(said)) break;
    }
    const port = /ws:\/\/[^:]+:(\d+)/.exec(said)?.[1];
    if (!port) throw new Error(`Chrome did not start:\n${said}`);
    const pages = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()) as {
      type: string;
      webSocketDebuggerUrl: string;
    }[];
    const socket = new WebSocket(pages.find((p) => p.type === "page")!.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      socket.onopen = resolve;
      socket.onerror = reject;
    });
    let count = 0;
    const waiting = new Map<number, (message: Record<string, any>) => void>();
    let loaded = () => {};
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      waiting.get(message.id)?.(message);
      waiting.delete(message.id);
      if (message.method === "Page.loadEventFired") loaded();
      if (message.method === "Runtime.exceptionThrown") {
        const { text, exception } = message.params.exceptionDetails;
        console.error(`in the page: ${exception?.description ?? text}`);
      }
    };
    const call = (method: string, params: object = {}) =>
      new Promise<any>((resolve, reject) => {
        waiting.set(++count, ({ result, error }) =>
          error ? reject(new Error(`${method}: ${error.message}`)) : resolve(result),
        );
        socket.send(JSON.stringify({ id: count, method, params }));
      });
    await call("Page.enable");
    await call("Runtime.enable");
    const there = new Promise<void>((resolve) => (loaded = resolve));
    await call("Page.navigate", { url });
    await there;
    return {
      async run(expression) {
        const { result, exceptionDetails: wrong } = await call("Runtime.evaluate", {
          expression,
          awaitPromise: true,
          returnByValue: true,
        });
        if (wrong) throw new Error(wrong.exception?.description ?? wrong.text);
        return result.value;
      },
      async choose(input, folder) {
        const { root } = await call("DOM.getDocument");
        const { nodeId } = await call("DOM.querySelector", { nodeId: root.nodeId, selector: input });
        await call("DOM.setFileInputFiles", { nodeId, files: [folder] });
      },
      async shot() {
        const { data } = await call("Page.captureScreenshot", { format: "png" });
        return Buffer.from(data, "base64");
      },
      close,
    };
  } catch (e) {
    await close();
    throw e;
  }
}
