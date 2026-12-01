#!/usr/bin/env python3
"""Create compressed in-exe resources from the freshly built Windows media engine."""

import argparse
import gzip
import shutil
from pathlib import Path

ap = argparse.ArgumentParser(description=__doc__)
ap.add_argument("runtime", type=Path)
ap.add_argument("out", type=Path)
args = ap.parse_args()
args.out.mkdir(parents=True, exist_ok=True)
files = sorted(p for p in args.runtime.iterdir() if p.name in {"ffmpeg.exe", "ffprobe.exe"} or p.suffix == ".dll")
assert {"ffmpeg.exe", "ffprobe.exe"}.issubset(p.name for p in files)
assert not list(args.out.glob("*.gz")), "Usa una carpeta vacía para no arrastrar DLLs antiguas."
for file in files:
    with file.open("rb") as contents:
        assert contents.read(2) == b"MZ", f"No es un ejecutable de Windows: {file}"
        contents.seek(0)
        target = args.out / (file.name + ".gz")
        with target.open("wb") as output, gzip.GzipFile(filename="", mode="wb", fileobj=output, mtime=0) as compressed:
            shutil.copyfileobj(contents, compressed)
        print(f"{file.name}: {file.stat().st_size:,} → {target.stat().st_size:,} bytes")
