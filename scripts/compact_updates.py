"""Build optional compact updates from the exact release artifacts, before SHA256SUMS."""
import gzip
import hashlib
import io
import json
from pathlib import Path
import struct
import sys
import tarfile
import zipfile


def desktop(src):
    dst = src.with_name("compact-" + src.name)
    models = {}
    mac = src.name.startswith("Tags-macos")
    root = "Tags.app/Contents/Resources/" if mac else src.name.split(".")[0] + "/"
    prefix = root + "assets/models/"

    def omit(name, stream):
        if not name.startswith(prefix):
            return False
        leaf = name[len(prefix):]
        if not leaf or "/" in leaf:
            return False
        if leaf.endswith(".json"):  # include frequently regenerated label and scene metadata
            return False
        if mac and leaf.startswith("._"):  # ditto metadata, absent on the installed filesystem
            return True
        with stream() as f:
            models[leaf] = hashlib.sha256(f.read()).hexdigest()
        return True

    manifest = "reuse.json"  # outside the signed app
    if src.suffix == ".zip":
        with zipfile.ZipFile(src) as z, zipfile.ZipFile(dst, "w") as out:
            for entry in z.infolist():
                if not omit(entry.filename, lambda: z.open(entry)):
                    out.writestr(entry, z.read(entry))
            out.writestr(manifest, json.dumps(models))
    else:
        with tarfile.open(src) as t, tarfile.open(dst, "w:gz") as out:
            for entry in t:
                if entry.isfile() and omit(entry.name, lambda: t.extractfile(entry)):
                    continue
                out.addfile(entry, t.extractfile(entry) if entry.isfile() else None)
            data = json.dumps(models).encode()
            info = tarfile.TarInfo(manifest)
            info.size = len(data)
            out.addfile(info, io.BytesIO(data))
    if not models:
        raise ValueError(f"No models found in {src}")
    return dst


def android(src):
    # Preserve APK signatures, alignment, headers and central directory byte for byte.
    # Only STORED model payloads are reconstructed from installed assets.
    dst = src.with_suffix(".tagsupdate")
    with zipfile.ZipFile(src) as z, src.open("rb") as f, gzip.open(dst, "wb", compresslevel=6) as out:
        digest = hashlib.sha256()
        while chunk := f.read(1024 * 1024):
            digest.update(chunk)
        out.write(b"TAGSAPK1" + digest.digest())
        previous = 0

        def literal(end):
            f.seek(previous)
            out.write(struct.pack(">i", end - previous))
            out.write(f.read(end - previous))

        for entry in sorted(z.infolist(), key=lambda e: e.header_offset):
            if entry.compress_type or not entry.filename.startswith(("assets/models/", "assets/meaning/")) or not entry.file_size:
                continue
            f.seek(entry.header_offset + 26)
            start = entry.header_offset + 30 + sum(struct.unpack("<HH", f.read(4)))
            literal(start)
            name = entry.filename.removeprefix("assets/").encode("ascii")
            out.write(struct.pack(">H", len(name)) + name + struct.pack(">i", entry.file_size))
            previous = start + entry.file_size
        if not previous:
            raise ValueError(f"No stored models in {src}")
        literal(src.stat().st_size)
        out.write(b"\0\0")
    return dst


if __name__ == "__main__":
    for path in sorted(Path(sys.argv[1]).glob("Tags-*")):
        if path.name.endswith((".zip", ".tar.gz", ".apk")):
            result = android(path) if path.suffix == ".apk" else desktop(path)
            print(result.name, result.stat().st_size, "of", path.stat().st_size)
