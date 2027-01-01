#!/usr/bin/env python3
"""Prepare an owner-signed Afterglow updater release. This script never reads
a private signing key and never uploads or publishes anything.
"""
from __future__ import annotations

import argparse
import base64
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
REPOSITORY = "suprajithkatta/afterglow-studio"
# Public source snapshot: private tagged CI candidate construction is disabled.
# The synthetic identifier exists only for offline policy tests.
PRIVATE_TAG_CANDIDATES_ENABLED = False
PRIVATE_BUILD_REPOSITORY = "fixture-owner/fixture-private-build"
PUBLIC_KEY_FILE = ROOT / "Scripts/keys/afterglow-updater-public.key"
PUBLIC_KEY_SHA256 = "8ec5775d7904d70aac527c34794314802fb3a382981b93dca6e67a3d0c001b90"
GITHUB_API = "https://api.github.com/repos/" + REPOSITORY
RELEASES = "https://github.com/" + REPOSITORY + "/releases/download"
VERSION_PATTERN = re.compile(r"0|[1-9][0-9]*")
BASELINE = (0, 1, 0)
NOTICE_STATUS = "PUBLIC BINARY PUBLICATION STATUS: INVENTORY GENERATED — MANUAL LICENSE REVIEW REQUIRED"
MAX_INSTALLER_BYTES = 128 * 1024 * 1024

def version_tuple(version: str) -> tuple[int, int, int]:
    parts = version.split(".")
    if len(parts) != 3 or any(not VERSION_PATTERN.fullmatch(p) for p in parts):
        raise ValueError("Release version must be stable numeric MAJOR.MINOR.PATCH")
    return tuple(map(int, parts))

def app_version(root: Path = ROOT) -> str:
    config = json.loads((root / "crates/afterglow-desktop/tauri.conf.json").read_text())
    cargo = tomllib.loads((root / "crates/afterglow-desktop/Cargo.toml").read_text())
    lock = tomllib.loads((root / "Cargo.lock").read_text())
    pkg = json.loads((root / "apps/desktop-ui/package.json").read_text())
    npm_lock = json.loads((root / "apps/desktop-ui/package-lock.json").read_text())
    desktop = [p["version"] for p in lock["package"] if p["name"] == "afterglow-desktop" and "source" not in p]
    versions = [config["version"], cargo["package"]["version"], pkg["version"], npm_lock["version"],
                npm_lock["packages"][""]["version"], *desktop]
    if len(desktop) != 1 or len(set(versions)) != 1:
        raise ValueError("Desktop, Tauri, frontend and lockfile versions must agree")
    version_tuple(versions[0])
    return versions[0]

def public_key(value: str) -> tuple[str, bytes, str]:
    # Tauri public keys are base64 of a two-line Minisign Ed25519 public key.
    # Reject private-key format, control characters and multiline ENV injection.
    key = value.strip()
    if not key or len(key) > 4096 or not re.fullmatch(r"[A-Za-z0-9+/=]+", key):
        raise ValueError("A valid Tauri updater PUBLIC key is required")
    decoded = base64.b64decode(key, validate=True)
    lines = decoded.decode("utf-8").splitlines()
    if len(lines) != 2 or not lines[0].startswith("untrusted comment: "):
        raise ValueError("Expected a Minisign public key")
    raw = base64.b64decode(lines[1], validate=True)
    if len(raw) != 42 or raw[:2] != b"Ed":
        raise ValueError("Expected an Ed25519 public key, not a private key")
    return key, decoded, hashlib.sha256(key.encode("ascii")).hexdigest()

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None

def request_json(url: str, data: dict | None = None, *, allow_404=False):
    # All URLs are constants. No GitHub credential, user-agent identifiers
    # beyond a generic product label, or redirects are passed to these APIs.
    request = urllib.request.Request(url, data=json.dumps(data).encode() if data is not None else None,
        headers={"User-Agent": "Afterglow-release-verification", "Accept": "application/json", "Content-Type": "application/json"})
    try:
        with urllib.request.build_opener(NoRedirect()).open(request, timeout=60) as response:
            raw = response.read(2 * 1024 * 1024 + 1)
            if len(raw) > 2 * 1024 * 1024:
                raise ValueError("Release verification response exceeded size limit")
            return json.loads(raw)
    except urllib.error.HTTPError as err:
        if allow_404 and err.code == 404:
            return None
        raise ValueError("Public release verification service failed") from None

def previous_public_version() -> str | None:
    repo = request_json(GITHUB_API)
    if repo.get("full_name") != REPOSITORY or repo.get("private") is not False:
        raise ValueError("The authorized release repository must be public")
    release = request_json(GITHUB_API + "/releases/latest", allow_404=True)
    if release is None:
        return None
    tag = release.get("tag_name", "")
    if not tag.startswith("v") or release.get("draft") or release.get("prerelease"):
        raise ValueError("Latest public release must have a stable vMAJOR.MINOR.PATCH tag")
    version_tuple(tag[1:])
    return tag[1:]

def strictly_newer(version: str, previous: str | None) -> None:
    if version_tuple(version) <= (version_tuple(previous) if previous else BASELINE):
        raise ValueError("A public updater release must strictly increase the version")

def audit_locked(root: Path = ROOT) -> None:
    cargo = tomllib.loads((root / "Cargo.lock").read_text())
    npm = json.loads((root / "apps/desktop-ui/package-lock.json").read_text())
    pairs = {(p["name"], p["version"], "crates.io") for p in cargo["package"]
             if p.get("source", "").startswith("registry+")}
    for path, package in npm["packages"].items():
        if path and "version" in package:
            pairs.add((package.get("name") or path.rsplit("node_modules/", 1)[-1], package["version"], "npm"))
    findings = []
    pairs = sorted(pairs)
    for start in range(0, len(pairs), 80):
        batch = pairs[start:start + 80]
        payload = {"queries": [{"package": {"name": name, "ecosystem": kind}, "version": version}
                               for name, version, kind in batch]}
        result = request_json("https://api.osv.dev/v1/querybatch", payload).get("results", [])
        if len(result) != len(batch) or any(r.get("next_page_token") for r in result):
            raise ValueError("OSV check returned incomplete results")
        for (name, version, kind), item in zip(batch, result):
            for vuln in item.get("vulns", []):
                findings.append(f"{kind} {name}@{version}: {vuln['id']}")
    if findings:
        raise ValueError("Locked dependency advisory check failed: " + "; ".join(findings))
    print(f"OSV: checked {len(pairs)} locked public packages; no known advisory records.")

def ci_prepare() -> None:
    version = app_version()
    ref = os.environ.get("GITHUB_REF", "")
    prepare = (PRIVATE_TAG_CANDIDATES_ENABLED
               and os.environ.get("GITHUB_REPOSITORY") == PRIVATE_BUILD_REPOSITORY
               and os.environ.get("GITHUB_EVENT_NAME") == "push"
               and ref.startswith("refs/tags/"))
    candidate = "No"
    key, fingerprint, previous = "", "none", "not requested"
    if prepare:
        if os.environ.get("RELEASE_REPOSITORY_PRIVATE", "").lower() != "true" or ref != f"refs/tags/v{version}":
            raise ValueError("Prepare updater candidates only from the private repository's exact version tag")
        # The public trust anchor is tracked in the reviewed source, not a
        # variable/secret. A future rotation must explicitly review this file.
        key, _, fingerprint = public_key(PUBLIC_KEY_FILE.read_text(encoding="ascii"))
        if fingerprint != PUBLIC_KEY_SHA256:
            raise ValueError("Tracked updater public key does not match the reviewed trust anchor")
        previous = previous_public_version()
        strictly_newer(version, previous)
        audit_locked()
        candidate = "Yes"
    # The only key sent to the compiler is the validated tracked public key. Ordinary
    # review builds explicitly clear it. The private key is never in this job.
    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as env:
        for name, value in [
            ("AFTERGLOW_VERSION", version), ("AFTERGLOW_UPDATE_PUBLIC_KEY", key),
            ("AFTERGLOW_UPDATER_CANDIDATE", candidate),
            ("AFTERGLOW_UPDATE_KEY_FINGERPRINT", fingerprint),
            ("AFTERGLOW_PREVIOUS_PUBLIC_VERSION", previous or "none"),
        ]:
            env.write(f"{name}={value}\n")
    print(f"Release version {version}; updater candidate: {candidate}.")

def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()

def read_build_info(directory: Path) -> dict[str, str]:
    result = {}
    for line in (directory / "build-info.txt").read_text(encoding="utf-8-sig").splitlines():
        name, delimiter, value = line.partition(": ")
        if delimiter and name in {"Version", "Ref", "Updater candidate", "Updater public key SHA-256"}:
            if name in result:
                raise ValueError("Duplicate build metadata field")
            result[name] = value
    return result

def verify_checksums(directory: Path, names: list[str]) -> None:
    entries = {}
    for line in (directory / "SHA256SUMS.txt").read_text(encoding="utf-8-sig").splitlines():
        digest, delimiter, name = line.partition("  ")
        if not delimiter or not re.fullmatch(r"[0-9a-fA-F]{64}", digest) or name in entries:
            raise ValueError("Invalid or duplicate build checksum entry")
        entries[name] = digest.lower()
    for name in names:
        if entries.get(name) != sha256(directory / name):
            raise ValueError(f"Artifact checksum mismatch: {name}")

def signed_metadata(signature: str, version: str, filename: str) -> bytes:
    blob = base64.b64decode(signature.strip(), validate=True)
    lines = blob.decode("utf-8").splitlines()
    if len(lines) != 4 or not lines[2].startswith("trusted comment: "):
        raise ValueError("Invalid updater signature format")
    fields = {}
    for field in lines[2].removeprefix("trusted comment: ").split("\t"):
        name, delimiter, value = field.partition(":")
        if not delimiter or name in fields:
            raise ValueError("Invalid or duplicate signed metadata")
        fields[name] = value
    if fields.get("version") != version or fields.get("file") != filename:
        raise ValueError("Signature must bind the exact release version and installer filename")
    return blob

def verify_signature(minisign: str, installer: Path, key: bytes, signature: bytes) -> None:
    executable = shutil.which(minisign)
    if not executable:
        raise ValueError("Install the official Minisign verification utility first")
    # The temporary files contain a PUBLIC key and signature only.
    with tempfile.TemporaryDirectory(prefix="afterglow-release-verify-") as directory:
        public = Path(directory) / "release.pub"
        sig = Path(directory) / "release.minisig"
        public.write_bytes(key)
        sig.write_bytes(signature)
        try:
            subprocess.run([executable, "-V", "-q", "-m", str(installer), "-p", str(public), "-x", str(sig)],
                           check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180)
        except (subprocess.SubprocessError, OSError):
            raise ValueError("Updater cryptographic signature verification failed") from None

def installer_name(version: str) -> str:
    version_tuple(version)
    return f"Afterglow_{version}_x64-setup.exe"

def make_manifest(version: str, signature: str) -> dict:
    filename = installer_name(version)
    return {"version": version, "pub_date": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
            "notes": "Afterglow Windows update",
            "platforms": {"windows-x86_64-nsis": {
                "signature": signature.strip(), "url": f"{RELEASES}/v{version}/{filename}"
            }}}

def manifest(args: argparse.Namespace) -> None:
    directory = args.release_dir.resolve()
    info = read_build_info(directory)
    version = app_version()
    if info.get("Version") != version or info.get("Ref") != f"refs/tags/v{version}" or info.get("Updater candidate") != "Yes":
        raise ValueError("Use a verified updater-candidate build from the matching version tag")
    _, key, fingerprint = public_key(args.public_key.read_text(encoding="utf-8-sig"))
    if fingerprint != PUBLIC_KEY_SHA256 or fingerprint != info.get("Updater public key SHA-256"):
        raise ValueError("Owner public key does not match the key embedded by the build")
    if not args.license_reviewed or NOTICE_STATUS not in (directory / "THIRD_PARTY_NOTICES.txt").read_text(encoding="utf-8-sig"):
        raise ValueError("Strict notice inventory and explicit manual license review are required")
    filename = installer_name(version)
    relative = f"installer/{filename}"
    installer = directory / relative
    if not installer.is_file() or not 0 < installer.stat().st_size <= MAX_INSTALLER_BYTES:
        raise ValueError("Expected exact bounded Windows NSIS installer")
    verify_checksums(directory, [relative, "build-info.txt", "LICENSE.txt", "THIRD_PARTY_NOTICES.txt"])
    signature_path = installer.with_name(filename + ".sig")
    signature = signature_path.read_text(encoding="ascii").strip()
    if len(signature) > 16384:
        raise ValueError("Updater signature exceeds expected size")
    raw = signed_metadata(signature, version, filename)
    verify_signature(args.minisign, installer, key, raw)
    strictly_newer(version, previous_public_version())
    # Recheck the public advisory database immediately before manifest creation.
    audit_locked()
    output = directory / "latest.json"
    with output.open("x", encoding="utf-8", newline="\n") as handle:
        json.dump(make_manifest(version, signature), handle, indent=2)
        handle.write("\n")
    print(f"Verified manifest for {version}. No files have been uploaded.")

def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="command", required=True)
    modes.add_parser("ci-prepare", help="validate version and optionally bind an owner public key in private CI")
    release = modes.add_parser("manifest", help="verify the owner-signed installer and produce latest.json locally")
    release.add_argument("--release-dir", type=Path, required=True)
    release.add_argument("--public-key", type=Path, required=True, help="Tauri PUBLIC .pub file only")
    release.add_argument("--license-reviewed", action="store_true", help="confirm completed manual notice/license review")
    release.add_argument("--minisign", default="minisign", help="official Minisign verification executable")
    args = parser.parse_args()
    try:
        ci_prepare() if args.command == "ci-prepare" else manifest(args)
    except (ValueError, OSError, KeyError, UnicodeError, urllib.error.URLError) as err:
        # Do not echo filesystem exceptions, environment values, or signature content.
        print("Release verification failed: " + (str(err) if isinstance(err, ValueError) and not isinstance(err, UnicodeError) else type(err).__name__))
        return 1
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
