#!/usr/bin/env python3
"""Package a native binary and exercise the extracted archive in isolation."""
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib


def run(*args, **kwargs):
    return subprocess.check_output(args, text=True, timeout=60, **kwargs).strip()


def sha256(path):
    with path.open("rb") as raw:
        return hashlib.file_digest(raw, "sha256").hexdigest()


def verify_archive(archive, members, version):
    # Scan the packaged bytes, including the executable and dependency notices.
    sensitive = re.compile(
        rb"wb_(?:mock|anthropic|dev|ops)_[a-fA-F0-9]{64}|"
        rb"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----\s+[A-Za-z0-9+/=]{32,}|"
        rb"sk-(?:proj-|ant-)?[A-Za-z0-9_-]{40,}|gh[pousr]_[A-Za-z0-9]{36,}"
    )
    with tempfile.TemporaryDirectory() as work, tarfile.open(archive) as tar:
        if tar.getnames() != list(members) or not all(item.isfile() for item in tar):
            raise SystemExit("Unexpected candidate archive contents")
        tar.extractall(work, filter="data")
        for name, original in members.items():
            extracted = Path(work, name)
            if sha256(extracted) != sha256(original):
                raise SystemExit(f"Archive content mismatch in {name}")
            if sensitive.search(extracted.read_bytes()):
                raise SystemExit(f"Possible credential in {name}")
        options = {"cwd": work, "env": {"HOME": work, "PATH": os.defpath}}
        if run("./waybrace", "--version", **options) != f"waybrace {version}":
            raise SystemExit("Executable version does not match Cargo.toml")
        result = run("./waybrace", "check-config", "--config", "waybrace.example.toml",
                     "--output", "json", **options)
        if json.loads(result)["status"] != "ok":
            raise SystemExit("Bundled example failed validation")
        print(run(sys.executable, "-I", "scripts/release_lab.py", "demo",
                  "--bin", "./waybrace", **options))


def main(target, binary, notices, output):
    binary, notices, output = map(Path, (binary, notices, output))
    details = run("file", "-b", str(binary))
    formats = {
        "aarch64-apple-darwin": ("Mach-O", "arm64"),
        "x86_64-unknown-linux-gnu": ("ELF", "x86-64"),
    }
    if target not in formats or not all(part in details for part in formats[target]):
        raise SystemExit("Executable format does not match a supported candidate target")
    version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    sbom = notices.with_name("SBOM.json")
    inventory = json.loads(sbom.read_text())
    expected = f"Waybrace v{version} third-party notices\nTarget {target}\n"
    if (not notices.read_text().startswith(expected) or not inventory["components"]
            or inventory["metadata"]["component"]["version"] != version
            or {"name": "waybrace:target", "value": target}
            not in inventory["metadata"]["properties"]):
        raise SystemExit("Notices or component inventory do not match the candidate")
    output.mkdir(parents=True, exist_ok=True)
    filename = f"waybrace-v{version}-{target}.tar.gz"
    revision = run("git", "rev-parse", "HEAD")
    timestamp = int(run("git", "show", "-s", "--format=%ct", revision))

    def normalized(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        info.mtime = timestamp
        info.mode = 0o755 if info.name == "waybrace" else 0o644
        return info

    with tempfile.TemporaryDirectory(dir=output) as staging:
        archive = Path(staging, filename)
        manifest = Path(staging, "BUILD.json")
        manifest.write_text(json.dumps({
            "revision": revision, "version": version, "target": target,
            "executable_sha256": sha256(binary), "cargo_lock_sha256": sha256(Path("Cargo.lock")),
        }, indent=2) + "\n")
        members = {
            "waybrace": binary,
            "LICENSE": Path("LICENSE"),
            "INSTALL.md": Path("docs/install.md"),
            "waybrace.example.toml": Path("waybrace.example.toml"),
            "THIRD_PARTY_NOTICES.txt": notices,
            "SBOM.json": sbom,
            "BUILD.json": manifest,
            "scripts/release_lab.py": Path("scripts/release_lab.py"),
            "scripts/mock_openai.py": Path("scripts/mock_openai.py"),
        }
        for guide in ("branding", "operations", "recovery", "reference", "budgets", "policy", "security", "configuration", "install", "quickstart", "clients"):
            path = Path(f"docs/{guide}.md")
            members[str(path)] = path
        for pattern in ("waybrace-*.svg", "waybrace-*.png", "favicon.*", "favicon-*.png",
                        "apple-touch-icon.png", "icon-*.png"):
            for path in sorted(Path("site/brand").glob(pattern)):
                members[str(path)] = path
        with archive.open("wb") as raw, gzip.GzipFile(
            fileobj=raw, filename="", mode="wb", mtime=timestamp
        ) as zipped, tarfile.open(fileobj=zipped, mode="w", format=tarfile.USTAR_FORMAT) as tar:
            for name, path in members.items():
                tar.add(path, arcname=name, filter=normalized, recursive=False)
        sidecar = archive.with_name(filename + ".sha256")
        sidecar.write_text(f"{sha256(archive)}  {filename}\n")
        verify_archive(archive, members, version)
        if sha256(archive) != sidecar.read_text().split()[0]:
            raise SystemExit("Candidate archive checksum mismatch")
        if run("git", "rev-parse", "HEAD") != revision:
            raise SystemExit("Candidate revision changed during packaging")
        for path in (archive, sidecar):
            if (output / path.name).exists():
                raise SystemExit("Choose a new output directory for this candidate")
        # A failed smoke test never places a candidate in the upload glob.
        for path in (archive, sidecar):
            os.link(path, output / path.name)
        print(f"{revision} waybrace {version} {details}")
        print(sidecar.read_text(), end="")


if __name__ == "__main__":
    if len(sys.argv) != 5:
        raise SystemExit("usage: package-candidate.py TARGET BINARY NOTICES OUTPUT_DIR")
    main(*sys.argv[1:])
