#!/usr/bin/env python3
"""Empaqueta los dos ejecutables ya compilados y su código fuente."""

import argparse
import json
from pathlib import Path
import subprocess
import tarfile
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent.parent
FEDORA = "x86_64-unknown-linux-gnu"
WINDOWS = "x86_64-pc-windows-gnullvm"


def cargo(*args):
    return subprocess.check_output(["cargo", *args], text=True, cwd=ROOT)


def dependencies(target, *, features=()):
    feature_args = ("--features", ",".join(features)) if features else ()
    metadata = json.loads(cargo(
        "metadata", "--locked", "--format-version", "1", "--filter-platform", target, *feature_args
    ))
    specs = {f'{p["name"]} v{p["version"]}': p for p in metadata["packages"] if p["source"]}
    tree = cargo(
        "tree", "--locked", "--target", target, "--edges", "normal", "--prefix", "none", *feature_args
    )
    names = {line.removesuffix(" (*)") for line in tree.splitlines()}
    return [specs[s] for s in sorted(names & specs.keys())]


def notices(packages):
    index = ["Dependencias de Tajo", "", "Consulta los textos incluidos por cada proyecto y su fuente original en crates.io.", ""]
    result = {}
    for package in packages:
        name = package["name"]
        version = package["version"]
        manifest = Path(package["manifest_path"])
        folder = f"Licencias/{name}-{version}"
        index.append(f'{name} {version} | {package["license"] or package["license_file"]} | https://crates.io/crates/{name}/{version}')
        for file in manifest.parent.iterdir():
            if file.is_file() and file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "PATENTS", "UNLICENSE", "COPYRIGHT")):
                result[f"{folder}/{file.name}"] = file.read_bytes()
        if package["license_file"]:
            file = manifest.parent / package["license_file"]
            if file.is_file():
                result[f"{folder}/{file.name}"] = file.read_bytes()
        if name == "epaint_default_fonts":
            for file in (manifest.parent / "fonts").glob("*.txt"):
                result[f"{folder}/fonts/{file.name}"] = file.read_bytes()
    result["Licencias/INDICE.txt"] = ("\n".join(index) + "\n").encode()
    return result


def write_tar(destination, directory, binary, extras):
    from io import BytesIO

    with tarfile.open(destination, "w:gz") as archive:
        for path, name in ((binary, "tajo"), (ROOT / "README.md", "README.md")):
            info = archive.gettarinfo(str(path), f"{directory}/{name}")
            info.uid, info.gid, info.uname, info.gname = 0, 0, "", ""
            info.mode = 0o755 if name == "tajo" else 0o644
            with path.open("rb") as content:
                archive.addfile(info, content)
        for name, content in extras.items():
            info = tarfile.TarInfo(f"{directory}/{name}")
            info.size = len(content)
            archive.addfile(info, BytesIO(content))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fedora", type=Path, required=True)
    parser.add_argument("--windows", type=Path, required=True)
    args = parser.parse_args()
    for binary, magic in ((args.fedora, b"\x7fELF"), (args.windows, b"MZ")):
        with binary.open("rb") as f:
            if f.read(len(magic)) != magic:
                raise SystemExit(f"El archivo no es un ejecutable del sistema esperado: {binary}")
    version = json.loads(cargo("metadata", "--no-deps", "--locked", "--format-version", "1"))["packages"][0]["version"]
    output = ROOT / "dist"
    output.mkdir(exist_ok=True)

    name = f"Tajo-{version}-Fedora-x86_64"
    write_tar(output / f"{name}.tar.gz", name, args.fedora, notices(dependencies(FEDORA)))

    name = f"Tajo-{version}-Windows-x64"
    with ZipFile(output / f"{name}.zip", "w", compression=ZIP_DEFLATED) as archive:
        archive.write(args.windows, f"{name}/Tajo.exe")
        archive.write(ROOT / "README.md", f"{name}/README.md")
        for path, content in notices(dependencies(WINDOWS)).items():
            archive.writestr(f"{name}/{path}", content)

    name = f"Tajo-{version}-codigo"
    sources = [ROOT / file for file in ("Cargo.toml", "Cargo.lock", "build.rs", "README.md", ".gitignore")]
    sources.extend(sorted((ROOT / "src").glob("*.rs")))
    sources.extend(sorted(path for path in (ROOT / "assets").glob("*") if path.is_file()))
    sources.extend(sorted(path for path in (ROOT / "scripts").iterdir() if path.suffix in {".py", ".sh"}))
    with ZipFile(output / f"{name}.zip", "w", compression=ZIP_DEFLATED) as archive:
        for path in sources:
            archive.write(path, f"{name}/{path.relative_to(ROOT)}")

    for path in sorted(output.iterdir()):
        print(f"{path.name}: {path.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
