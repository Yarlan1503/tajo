#!/usr/bin/env python3
"""Publica el EXE portable y sus fuentes y avisos de terceros por separado."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
from zipfile import ZIP_DEFLATED, ZipFile

from package import ROOT, WINDOWS, cargo, dependencies, notices

ap = argparse.ArgumentParser(description=__doc__)
ap.add_argument("exe", type=Path)
ap.add_argument("build", type=Path, help="Directorio con sources/, upstream/ y build/")
ap.add_argument("llvm_license", type=Path)
args = ap.parse_args()
version = json.loads(cargo("metadata", "--no-deps", "--locked", "--format-version", "1"))["packages"][0]["version"]
name = f"Tajo-{version}-Windows"
output = ROOT / "dist"
output.mkdir(exist_ok=True)
exe = output / f"{name}-x64.exe"
sources = output / f"{name}-fuentes-y-licencias.zip"
with args.exe.open("rb") as binary:
    assert binary.read(2) == b"MZ", "No es un ejecutable PE"
app_files = [ROOT / f for f in ["Cargo.toml", "Cargo.lock", "build.rs", "README.md", ".gitignore"]]
app_files.extend(ROOT.glob("src/*.rs"))
app_files.extend(p for p in (ROOT / "assets").iterdir() if p.is_file())
app_files.extend(p for p in (ROOT / "scripts").iterdir() if p.suffix in {".py", ".sh"})
media_sources = {
    "ffmpeg-9.1.tar.xz": "1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433",
    "openh264-2.7.0.tar.gz": "5178775c8b440073e70920e97d195efff721c0e56d0a78cc82c919e95d54924d",
}
with ZipFile(sources, "w", compression=ZIP_DEFLATED) as archive:
    for path in sorted(app_files):
        archive.write(path, f"Tajo/{path.relative_to(ROOT)}")
    for filename, digest in media_sources.items():
        path = args.build / "sources" / filename
        assert hashlib.sha256(path.read_bytes()).hexdigest() == digest, path
        archive.write(path, f"Fuentes del motor/{filename}")
    for filename in ("ffmpeg-9.1.tar.xz.asc", "ffmpeg-devel.asc"):
        archive.write(args.build / "sources" / filename, f"Fuentes del motor/{filename}")
    archive.writestr("Fuentes del motor/SHA256SUMS.txt", "".join(f"{digest}  {file}\n" for file, digest in media_sources.items()))
    for path, content in notices(dependencies(WINDOWS, features=("portable-windows",))).items():
        archive.writestr(f"Tajo/{path}", content)
    archive.write(args.build / "upstream/ffmpeg-9.1/COPYING.LGPLv2.1", "Licencias del motor/FFmpeg-COPYING.LGPLv2.1.txt")
    archive.write(args.build / "upstream/openh264-2.7.0/LICENSE", "Licencias del motor/OpenH264-LICENSE.txt")
    archive.write(args.llvm_license, "Licencias del motor/llvm-mingw-LICENSE.txt")
    archive.writestr("Licencias del motor/ORIGEN.txt", "FFmpeg 9.1: https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz\nOpenH264 2.7.0: https://github.com/cisco/openh264/tree/v2.7.0\nLLVM-MinGW UCRT: https://github.com/mstorsjo/llvm-mingw/releases/tag/20261117\nLas instrucciones y scripts de compilación se incluyen en Tajo/.\n")
shutil.copyfile(args.exe, exe)
for path in (exe, sources):
    print(f"{path}: {path.stat().st_size:,} bytes")
