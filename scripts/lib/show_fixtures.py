"""Fixture import inventory: ignore Finder metadata, hash exactly like library.rs.

Only package import tooling filters hidden files; the engine's hash is unchanged.
"""
import hashlib
import os
from pathlib import Path
import struct
import zipfile


class FixtureFailure(RuntimeError):
    """Curated fixture inventory failure, safe for the kit's entrypoints."""


def package_files(directory):
    directory = Path(directory)
    files = []
    for base, dirs, names in os.walk(directory, followlinks=False):
        dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d != "__MACOSX")
        for name in sorted(dirs + names):
            path = Path(base) / name
            if name.startswith(".") or name == "__MACOSX":
                continue
            if path.is_symlink():
                raise FixtureFailure("fixture package contains a link")
            if path.is_file():
                files.append(path.relative_to(directory).as_posix())
            elif not path.is_dir():
                raise FixtureFailure("fixture package contains a non-regular file")
    return sorted(files)


def package_hash(directory):
    h = hashlib.sha256(b"noplayout-package-v1\0")
    for name in package_files(directory):
        path, data = name.encode("utf-8"), (Path(directory) / name).read_bytes()
        h.update(struct.pack(">Q", len(path)))
        h.update(path)
        h.update(struct.pack(">Q", len(data)))
        h.update(data)
    return h.hexdigest()


def package_zip(directory, archive):
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as z:
        for name in package_files(directory):
            z.write(Path(directory) / name, name)
