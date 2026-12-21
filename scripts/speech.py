#!/usr/bin/env python3
"""Download the speech models that dictation uses, about 730 MB.

They go to ~/.local/share/veron/speech. Run it again to go on with a download
that was cut short.
"""
import argparse
import hashlib
import os
import subprocess
import sys
from pathlib import Path

HOST = "https://huggingface.co"
# Where, at which revision, what, and its SHA-256.
MODELS = [
    ("handy-computer/silero-vad-v6.2-gguf", "97bbd75179f535e4708bccdf61e9278b8b60dfc7",
     "silero-vad-v6.2-F32.gguf", "0d871a800c420fdd5d1b17a3aea4296d1c39608f0ff4a9295eb76457eb1c88e6"),
    ("handy-computer/parakeet-unified-en-0.6b-gguf", "7e948f21b7bdbac698d3318db9d350f1096f3b6c",
     "parakeet-unified-en-0.6b-Q8_0.gguf", "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795"),
]
FOLDER = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "veron/speech"


def digest(path: Path) -> str:
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def main() -> None:
    argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter).parse_args()
    FOLDER.mkdir(parents=True, exist_ok=True)
    for repo, revision, name, sha in MODELS:
        file, part = FOLDER / name, FOLDER / (name + ".part")
        if file.exists():
            print(f"{name}: already there")
            continue
        print(f"{name}:")
        # A finished download that was not checked yet has nothing left to get.
        if not (part.exists() and digest(part) == sha):
            fetched = subprocess.run(["curl", "--fail", "--location", "--progress-bar", "--continue-at", "-",
                                      "--output", str(part), f"{HOST}/{repo}/resolve/{revision}/{name}"])
            if fetched.returncode:
                sys.exit(f"{name} did not download; run this again to go on")
            if digest(part) != sha:
                part.unlink()
                sys.exit(f"{name} arrived damaged; run this again")
        part.replace(file)
    print("dictation is ready")


if __name__ == "__main__":
    main()
