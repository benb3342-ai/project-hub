"""Prints the licences of all the software built into Project Hub.

Run it from the top folder, after `npm ci` in web.
"""

import json
import subprocess
from pathlib import Path


def licence_texts(folder: Path) -> list[str]:
    names = ("licen", "copying", "notice")
    files = sorted(path for path in folder.iterdir() if path.is_file() and path.name.lower().startswith(names))
    return [path.read_text(errors="replace").strip() for path in files]


def rust_packages():
    command = ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform=x86_64-unknown-linux-musl"]
    metadata = json.loads(subprocess.check_output(command))
    for package in metadata["packages"]:
        if package["source"]:
            yield package["name"], package["version"], package["license"], Path(package["manifest_path"]).parent


def web_packages():
    lock = json.loads(Path("web/package-lock.json").read_text())
    for path, package in lock["packages"].items():
        if path and not package.get("dev") and not package.get("optional"):
            yield path.rpartition("node_modules/")[2], package["version"], package.get("license"), Path("web") / path


print("Project Hub includes the software below. Each part keeps its own licence.")
seen = {}
for name, version, licence, folder in [*rust_packages(), *web_packages()]:
    print(f"\n{'=' * 80}\n{name} {version}: {licence or 'see below'}")
    for text in licence_texts(folder):
        # Many parts share the same text, so print each one once.
        if text in seen:
            print(f"\n(The same text as {seen[text]}.)")
        else:
            seen[text] = f"{name} {version}"
            print(f"\n{text}")
