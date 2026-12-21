"""Pictures from the web, kept on disk for veron to draw: covers and faces."""
import hashlib
import os
import sys
import threading
import time
import urllib.request
from pathlib import Path

FOLDER = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "veron/pictures"
LARGEST = 8 << 20
KEPT = 30 * 86400
asked = set()
lock = threading.Lock()


def fetch(url):
    """The file for `url`, or "" while there is none. The first call has it
    downloaded in the background."""
    if not url.startswith("https://"):
        return ""
    path = FOLDER / hashlib.sha256(url.encode()).hexdigest()
    if path.is_file():
        return str(path)
    with lock:
        if url in asked:
            return ""
        asked.add(url)
    threading.Thread(target=download, args=(url, path), daemon=True).start()
    return ""


def download(url, path):
    try:
        request = urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"})
        with urllib.request.urlopen(request, timeout=10) as answer:
            data = answer.read(LARGEST + 1)
        if len(data) > LARGEST:
            raise OSError("too large")
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")
        part.write_bytes(data)
        part.replace(path)
    except OSError as error:
        print("Picture:", error, file=sys.stderr)


def prune():
    """Forget pictures fetched long ago."""
    for path in FOLDER.glob("*"):
        try:
            if time.time() - path.stat().st_mtime > KEPT:
                path.unlink()
        except OSError:
            pass
