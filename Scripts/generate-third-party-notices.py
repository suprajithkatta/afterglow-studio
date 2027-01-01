#!/usr/bin/env python3
"""Collect actual dependency notices for the locked Windows build.

Run after: npm ci (apps/desktop-ui), cargo fetch --locked --target x86_64-pc-windows-msvc.
No third-party code is executed by this script; only metadata and legal text
files are read. Cargo may fetch missing sources from the locked crates.io graph. The documented, pinned upstream legal source downloads are optional
notice sources, not a tool installation. Private QA may generate an explicitly
incomplete inventory; use --strict before any public binary publication.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import http.client
import json
import re
import subprocess
import sys
import tarfile
import urllib.request
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"
MAX_TEXT = 2 * 1024 * 1024
MAX_DOWNLOAD = 64 * 1024 * 1024
LEGAL_FILE = re.compile(r"^(licen[cs]e|copying|copyright|notice|unlicense)(?:[-_. ].*)?$", re.I)
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense)(?:[-_. ].*)?$", re.I)
NSIS_URL = "https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip"
NSIS_SHA1 = "db14f8af2ea346b786c6ae19343f61aaf5e09b8e"
NSIS_SOURCE = "https://sourceforge.net/projects/nsis/files/NSIS%203/3.13/"
PLUGIN_SOURCE = "https://github.com/tauri-apps/nsis-tauri-utils/tree/nsis_tauri_utils-v0.6.1"
PLUGIN_MIT_URL = "https://raw.githubusercontent.com/tauri-apps/nsis-tauri-utils/nsis_tauri_utils-v0.6.1/LICENSE_MIT"
PLUGIN_ARCHIVE_URL = "https://github.com/tauri-apps/nsis-tauri-utils/releases/download/nsis_tauri_utils-v0.6.1/nsis_tauri_utils.zip"
PLUGIN_SHA256 = "83aede92017ac290a7f2bd606b01950cab2c0e88093d5f2dc9d2ae83bd94db96"
# Proven from the exact upstream release build log:
# https://github.com/tauri-apps/nsis-tauri-utils/actions/runs/44782491012/job/136448554597
# The log locks 4 crates, compiles these versions, and reports PLUGIN_SHA256.
PLUGIN_DEPS = [
    ("nsis-plugin", "0.1.2", "0e852f681af8063801d7cc4d611e95eec8129e80987c038c4fb96e205a6e5e04"),
    ("semver", "1.0.28", "8a7852d02fc848982e0c167ef163aaff9cd91dc640ba85e263cb1ce46fae51cd"),
    ("windows-sys", "0.61.2", "ae137229bcbd6cdf0f7b80a31df61766145077ddf49416a728b02cb3921ff3fc"),
    ("windows-link", "0.2.1", "f0805222e57f7521d6a62e36fa9163bc891acd422f971defe97d64e70d0a4fe5"),
]
PLUGIN_BUILD_SOURCE = "https://github.com/tauri-apps/nsis-tauri-utils/actions/runs/44782491012/job/136448554597"
# Checked against the exact crates.io archives' .cargo_vcs_info.json.
# These packages omit license files when published; read only the pinned
# upstream license text (or the steward's canonical MPL for selectors).
UPSTREAM_LICENSES = {
    ("tauri-plugin", "2.8.1"): (
        (
            "e8a798648533627cda58889c09ec970a47e56dc8", "Apache-2.0 OR MIT",
            "https://raw.githubusercontent.com/tauri-apps/tauri/e8a798648533627cda58889c09ec970a47e56dc8/LICENSE-MIT",
            "9dd42ea92cff2ede5cd477cbfcce051b2d0115c0ac7f368ee88cb545055dff1d",
            "upstream root LICENSE-MIT",
        ),
        (
            "e8a798648533627cda58889c09ec970a47e56dc8", "Apache-2.0 OR MIT",
            "https://raw.githubusercontent.com/tauri-apps/tauri/e8a798648533627cda58889c09ec970a47e56dc8/LICENSE-APACHE-2.0",
            "0d542e0c8804e39aa7f37eb00da5a762149dc682d7829451287e11b938e94594",
            "upstream root LICENSE-APACHE-2.0",
        ),
    ),
    ("selectors", "0.41.0"): (
        "34d25f741765a0bdb894f8271852e633299352d8", "MPL-2.0",
        "https://www.mozilla.org/media/MPL/2.0/index.f75d2927d3c1.txt",
        "3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04",
        "canonical MPL-2.0 text; upstream declares MPL-2.0 and omits the file",
    ),
    ("webview2-com", "0.39.1"): (
        "edc2caf886175ccaebe86078c9cfe1ae2a187328", "MIT",
        "https://raw.githubusercontent.com/wravery/webview2-rs/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE",
        "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73",
        "upstream root LICENSE",
    ),
    ("webview2-com-sys", "0.39.1"): (
        "edc2caf886175ccaebe86078c9cfe1ae2a187328", "MIT",
        "https://raw.githubusercontent.com/wravery/webview2-rs/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE",
        "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73",
        "upstream root LICENSE",
    ),
    ("webview2-com-macros", "0.8.1"): (
        "dffa41a8a46d3f5565eefbff2de57d38d399f158", "MIT",
        "https://raw.githubusercontent.com/wravery/webview2-rs/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE",
        "0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73",
        "upstream root LICENSE",
    ),
    ("whatlang", "0.16.4"): (
        "e599339cf9ad5fc29fc9d46dd4ad8d3f851c3143", "MIT",
        "https://raw.githubusercontent.com/greyblake/whatlang-rs/e599339cf9ad5fc29fc9d46dd4ad8d3f851c3143/LICENSE",
        "9fb62b415784b27e358a03677cac6b56de73425f4fdbb5f4ecf19650af5dfe0c",
        "upstream root LICENSE",
    ),
}


def read_text(data: bytes, *, legacy_windows: bool = False, maximum: int = MAX_TEXT) -> str:
    if not data or len(data) > maximum:
        raise ValueError("empty or oversized notice")
    if data.startswith((b"\xff\xfe", b"\xfe\xff")):
        text = data.decode("utf-16")
    else:
        try:
            text = data.decode("utf-8-sig")
        except UnicodeDecodeError:
            if not legacy_windows:
                raise
            text = data.decode("cp1252")
            # Only the verified legacy NSIS text archive uses this fallback.
            if any(not c.isprintable() and c not in "\r\n\t" for c in text):
                raise ValueError("non-text legacy notice")
    if "\x00" in text or not text.strip():
        raise ValueError("not a text notice")
    return text.replace("\r\n", "\n").replace("\r", "\n")


def in_directory(path: Path, directory: Path) -> bool:
    try:
        path.resolve().relative_to(directory.resolve())
        return True
    except (ValueError, OSError):
        return False


def legal_files(directory: Path, declared: str | None = None):
    """Return package-relative label, untruncated text, and opaque missing labels."""
    candidates: dict[str, Path] = {}
    issues: list[str] = []
    if not directory.is_dir():
        return [], ["package source directory missing"]
    for f in directory.iterdir():
        if f.is_file() and LEGAL_FILE.fullmatch(f.name):
            candidates[f.name] = f
        elif f.is_dir() and f.name.casefold() in ("licenses", "licences"):
            # A REUSE/SPDX licenses directory may contain non-LICENSE filenames.
            if not in_directory(f, directory):
                issues.append("external license-directory link was not read")
                continue
            for nested in f.rglob("*"):
                if nested.is_file():
                    candidates[nested.relative_to(directory).as_posix()] = nested
    declared_label = None
    if declared:
        path = Path(declared)
        path = path if path.is_absolute() else directory / path
        if in_directory(path, directory) and path.is_file():
            declared_label = path.resolve().relative_to(directory.resolve()).as_posix()
            candidates[declared_label] = path
        else:
            issues.append("declared license_file unavailable inside package")
    found = []
    for name, path in sorted(candidates.items(), key=lambda item: item[0].casefold()):
        if not in_directory(path, directory):
            issues.append("external legal-file link was not read")
            continue
        try:
            if path.stat().st_size > MAX_TEXT:
                raise ValueError("oversized")
            raw = path.read_bytes()
            content = read_text(raw)
        except (OSError, UnicodeError, ValueError):
            issues.append("unreadable legal file: " + name)
            continue
        found.append((name, content, name == declared_label or LICENSE_FILE.fullmatch(path.name) is not None
                      or name.split("/")[0].casefold() in ("licenses", "licences")))
    return found, issues


def runtime_graph(metadata: dict, root_name: str) -> list[dict]:
    """Conservative target-filtered closure including normal and build dependencies."""
    packages = {p["id"]: p for p in metadata["packages"]}
    roots = [p["id"] for p in packages.values()
             if p["name"] == root_name and p.get("source") is None]
    if len(roots) != 1 or not metadata.get("resolve"):
        raise ValueError("cannot resolve unique workspace root")
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    seen: set[str] = set()
    pending = roots[:]
    while pending:
        key = pending.pop()
        if key in seen:
            continue
        seen.add(key)
        if key not in nodes or key not in packages:
            raise ValueError("incomplete dependency graph")
        for dep in nodes[key]["deps"]:
            kinds = dep.get("dep_kinds", [])
            if not kinds or any(k.get("kind") != "dev" for k in kinds):
                pending.append(dep["pkg"])
    return sorted((packages[k] for k in seen if packages[k].get("source") is not None),
                  key=lambda p: (p["name"].casefold(), p["version"], p["id"]))


def download(url: str, maximum: int = MAX_DOWNLOAD) -> bytes:
    # Exact official versioned source URLs only. Never pass credentials/headers
    # containing user data; downloaded code is neither extracted nor executed.
    request = urllib.request.Request(url, headers={"User-Agent": "Afterglow-Notice-Inventory/1"})
    with urllib.request.urlopen(request, timeout=35) as response:
        data = response.read(maximum + 1)
    if not data or len(data) > maximum:
        raise ValueError("unexpected download size")
    return data


def archive_legal_files(data: bytes, *, legacy_windows: bool = False):
    """Read only named legal files in memory; never extract archived paths."""
    results, issues = [], []
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for member in sorted(archive.infolist(), key=lambda x: x.filename.casefold()):
            p = PurePosixPath(member.filename)
            if member.is_dir() or p.is_absolute() or ".." in p.parts:
                continue
            # License.nsh is an installer script, not a legal notice.
            if not LEGAL_FILE.fullmatch(p.name) or p.suffix.casefold() == ".nsh":
                continue
            try:
                if member.file_size > MAX_TEXT:
                    raise ValueError("oversized archived legal file")
                content = read_text(archive.read(member), legacy_windows=legacy_windows)
            except (OSError, ValueError, UnicodeError):
                issues.append("unreadable archived legal file: " + member.filename)
                continue
            results.append((member.filename, content, LICENSE_FILE.fullmatch(p.name) is not None))
    return results, issues


def upstream_fallback(pkg: dict, directory: Path, fetch_sources: bool):
    entry = UPSTREAM_LICENSES.get((pkg["name"], pkg["version"]))
    if not entry:
        return [], []
    if not fetch_sources:
        return [], ["pinned upstream legal text fetch not requested"]
    entries = entry if isinstance(entry[0], tuple) else (entry,)
    results = []
    try:
        vcs = directory / ".cargo_vcs_info.json"
        if not in_directory(vcs, directory):
            raise ValueError("unexpected VCS metadata path")
        actual = json.loads(vcs.read_text(encoding="utf-8"))
        for commit, expression, url, digest, description in entries:
            if actual["git"]["sha1"] != commit or pkg.get("license") != expression:
                raise ValueError("archive VCS/license declaration does not match reviewed source")
            raw = download(url, MAX_TEXT)
            if hashlib.sha256(raw).hexdigest() != digest:
                raise ValueError("upstream license text digest mismatch")
            label = f"{description}; commit {commit}; {url}"
            results.append((label, read_text(raw), True))
        return results, []
    except (OSError, ValueError, KeyError, UnicodeError, http.client.HTTPException) as exc:
        return [], ["pinned upstream license unavailable (" + type(exc).__name__ + ")"]


def crate_archive_legal_files(data: bytes, name: str, version: str):
    """Read legal files from an official checksum-verified .crate, not its code."""
    prefix = name + "-" + version
    results, issues = [], []
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        for member in sorted(archive.getmembers(), key=lambda x: x.name.casefold()):
            p = PurePosixPath(member.name)
            if not member.isfile() or p.is_absolute() or ".." in p.parts or not p.parts or p.parts[0] != prefix:
                continue
            if len(p.parts) != 2 and not (len(p.parts) >= 3 and p.parts[1].casefold() in ("licenses", "licences")):
                continue
            if not LEGAL_FILE.fullmatch(p.name) and p.parts[1].casefold() not in ("licenses", "licences"):
                continue
            try:
                if member.size > MAX_TEXT:
                    raise ValueError("oversized archived legal file")
                stream = archive.extractfile(member)
                if stream is None:
                    raise ValueError("not a regular legal file")
                content = read_text(stream.read(MAX_TEXT + 1))
            except (OSError, ValueError, UnicodeError):
                issues.append("unreadable archived legal file: " + member.name)
                continue
            results.append((member.name, content, LICENSE_FILE.fullmatch(p.name) is not None
                            or p.parts[1].casefold() in ("licenses", "licences")))
    return results, issues


def webview2_sdk_notices(pkg: dict, target: str, fetch_sources: bool):
    """Verify the exact Microsoft SDK redistributed via the locked MSVC loader."""
    sdk_version = "1.0.3800.47"
    source = ("https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/"
              + sdk_version + "/microsoft.web.webview2." + sdk_version + ".nupkg")
    # webview2-rs commit edc2caf886175ccaebe86078c9cfe1ae2a187328 sets this
    # version and copies native loader files from build/native/{arch}/.
    # The official package's x64 static library is byte-identical to the
    # locked webview2-com-sys 0.39.1 crate; the SDK is not the browser runtime.
    if pkg.get("version") != "0.39.1" or target != TARGET:
        return [], ["SDK loader version/target needs renewed provenance review"], source
    if not fetch_sources:
        return [], ["official SDK legal notice download not requested"], source
    try:
        directory = Path(pkg["manifest_path"]).resolve().parent
        path = directory / "x64" / "WebView2LoaderStatic.lib"
        if ("registry" not in directory.parts or "src" not in directory.parts
                or not in_directory(path, directory) or not path.is_file()
                or path.stat().st_size != 10500472):
            raise ValueError("unexpected installed SDK loader")
        digest = "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8"
        if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError("installed SDK loader digest mismatch")
        data = download(source)
        if hashlib.sha256(data).hexdigest() != "56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db":
            raise ValueError("official SDK package digest mismatch")
        files = []
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            loader = archive.getinfo("build/native/x64/WebView2LoaderStatic.lib")
            if loader.file_size != 10500472 or hashlib.sha256(archive.read(loader)).hexdigest() != digest:
                raise ValueError("SDK package loader does not match linked source")
            for name, expected, is_license in (
                ("LICENSE.txt", "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55", True),
                ("NOTICE.txt", "106423785c5b7eba0a8e61d1837f2132e9c828e20ad530f565d981c1df60dd90", False),
            ):
                member = archive.getinfo(name)
                if member.file_size > MAX_TEXT:
                    raise ValueError("oversized SDK notice")
                raw = archive.read(member)
                if hashlib.sha256(raw).hexdigest() != expected:
                    raise ValueError("SDK legal text digest mismatch")
                files.append((name, read_text(raw), is_license))
        return files, [], source
    except (OSError, ValueError, KeyError, UnicodeError, zipfile.BadZipFile, http.client.HTTPException) as exc:
        return [], ["verified SDK license/notice unavailable (" + type(exc).__name__ + ")"], source


# The exact generated legal report is shipped in rustc/share/doc/rust inside
# the official full Rust 1.101.0 Windows release archive. It exceeds MAX_TEXT,
# so only this checksum-pinned legal file gets a separate 4 MiB limit.
RUST_NOTICE_RELEASE = "1.101.0"
RUST_NOTICE_COMMIT = "4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25"
RUST_NOTICE_TARGET = "x86_64-pc-windows-msvc"
RUST_NOTICE_ARCHIVE = "https://static.rust-lang.org/dist/2026-12-24/rust-1.101.0-x86_64-pc-windows-msvc.tar.xz"
RUST_NOTICE_ARCHIVE_SHA256 = "453b2fdec4c8629e4c931da148eebcf1a622c4889baf8b4ed09003c78f73731a"
RUST_NOTICE_HTML = "rust-1.101.0-x86_64-pc-windows-msvc-COPYRIGHT-library.html.gz"
RUST_NOTICE_GZIP_SHA256 = "737c0def8b503b77739dc122897305529d8b92e9c1d740ba7f700166f4f28fe2"
RUST_NOTICE_HTML_SHA256 = "6ff267b906703be75054cd9148037ad347f3afa78f189108e60bd9933a0e3766"
RUST_NOTICE_SUPPLEMENT = "rust-1.101.0-library-additional-notices.txt"
RUST_NOTICE_SUPPLEMENT_SHA256 = "89000e5b26af675d3c71c2d0cbae8b6aead76c45bd79928bd8fdbf0ced170f44"
MAX_RUST_NOTICE_HTML = 4 * 1024 * 1024


class RustNoticeError(ValueError):
    """A safe, fixed diagnostic for a pinned Rust legal-asset check."""


def rust_library_notice_assets(root: Path, release: str, commit: str, host: str, target: str):
    """Fail closed unless the reviewed compiler and both local legal assets match."""
    if (release, commit, host, target) != (
        RUST_NOTICE_RELEASE, RUST_NOTICE_COMMIT, RUST_NOTICE_TARGET, RUST_NOTICE_TARGET
    ):
        raise RustNoticeError("Rust compiler/target is not the reviewed notice revision")
    directory = root / "Scripts" / "notices"
    if not in_directory(directory, root):
        raise RustNoticeError("unexpected Rust notice directory")

    def checked_asset(name: str, digest: str, maximum: int) -> bytes:
        path = directory / name
        if not in_directory(path, directory) or not path.is_file() or path.stat().st_size > maximum:
            raise RustNoticeError("missing or oversized pinned Rust notice: " + name)
        with path.open("rb") as stream:
            data = stream.read(maximum + 1)
        if len(data) > maximum or hashlib.sha256(data).hexdigest() != digest:
            raise RustNoticeError("pinned Rust notice checksum mismatch: " + name)
        return data

    compressed = checked_asset(RUST_NOTICE_HTML, RUST_NOTICE_GZIP_SHA256, MAX_TEXT)
    with gzip.GzipFile(fileobj=io.BytesIO(compressed), mode="rb") as stream:
        raw = stream.read(MAX_RUST_NOTICE_HTML + 1)
    if (len(raw) > MAX_RUST_NOTICE_HTML or
            hashlib.sha256(raw).hexdigest() != RUST_NOTICE_HTML_SHA256):
        raise RustNoticeError("generated Rust copyright checksum mismatch")
    supplement = checked_asset(RUST_NOTICE_SUPPLEMENT, RUST_NOTICE_SUPPLEMENT_SHA256, MAX_TEXT)
    provenance = (
        "COPYRIGHT-library.html (official Rust " + RUST_NOTICE_RELEASE +
        "; release archive: " + RUST_NOTICE_ARCHIVE +
        "; archive SHA256: " + RUST_NOTICE_ARCHIVE_SHA256 +
        "; HTML SHA256: " + RUST_NOTICE_HTML_SHA256 + ")"
    )
    # Keep the original generated HTML markup in the text inventory. This
    # preserves every attribution and license text without HTML-parser loss.
    return [
        (provenance, read_text(raw, maximum=MAX_RUST_NOTICE_HTML), False),
        ("Additional exact Rust library source license texts; SHA256: " +
         RUST_NOTICE_SUPPLEMENT_SHA256, read_text(supplement), True),
    ]


def rust_toolchain_notices(root: Path, target: str, fetch_sources: bool):
    """Collect the installed compiler's legal notices and verified std inventory."""
    files, issues = [], []
    source = None
    try:
        version = subprocess.run(["rustc", "-vV"], check=True, capture_output=True,
                                 encoding="utf-8").stdout
        commit = re.search(r"^commit-hash: ([0-9a-f]{40})$", version, re.M)
        release = re.search(r"^release: ([0-9.]+(?:[-.a-z0-9]+)?)$", version, re.M)
        host = re.search(r"^host: ([A-Za-z0-9_-]+)$", version, re.M)
        if not commit or not release or not host:
            raise ValueError("unknown compiler revision")
        source = "https://github.com/rust-lang/rust/tree/" + commit.group(1)
        sysroot = Path(subprocess.run(["rustc", "--print", "sysroot"], check=True,
                                     capture_output=True, encoding="utf-8").stdout.strip()).resolve()
        for name in ("LICENSE-MIT", "LICENSE-APACHE", "COPYRIGHT"):
            candidates = [sysroot / "share" / "doc" / "rust" / name,
                          sysroot / "share" / "doc" / "rust" / "html" / name,
                          sysroot / name]
            path = next((p for p in candidates if in_directory(p, sysroot) and p.is_file()), None)
            try:
                if path:
                    if path.stat().st_size > MAX_TEXT:
                        raise ValueError("oversized notice")
                    raw = path.read_bytes()
                    label = name + " (installed Rust " + release.group(1) + ")"
                elif fetch_sources:
                    url = "https://raw.githubusercontent.com/rust-lang/rust/" + commit.group(1) + "/" + name
                    raw = download(url, MAX_TEXT)
                    label = name + " (" + url + ")"
                else:
                    raise ValueError("missing installed notice")
                files.append((label, read_text(raw), name.startswith("LICENSE")))
            except (OSError, ValueError, UnicodeError, http.client.HTTPException):
                issues.append("Rust " + release.group(1) + " " + name + " unavailable")
        try:
            files.extend(rust_library_notice_assets(
                root, release.group(1), commit.group(1), host.group(1), target
            ))
        except (OSError, ValueError, UnicodeError, EOFError) as exc:
            reason = str(exc) if isinstance(exc, RustNoticeError) else type(exc).__name__
            issues.append("Rust " + release.group(1) +
                          " reviewed COPYRIGHT-library.html/supplement unavailable (" +
                          reason + ")")
    except (OSError, ValueError, subprocess.CalledProcessError):
        issues.append("installed Rust toolchain version/sysroot unavailable")
    return files, issues, source


def collect(root: Path, metadata: dict, target: str, fetch_installer: bool):
    blocks: list[str] = []
    missing: list[str] = []
    count = {"cargo": 0, "npm": 0, "installer": 0, "toolchain": 0, "sdk": 0, "texts": 0}

    def add(label: str, license_expr: str | None, files, issues=(), source_url=None):
        blocks.append("\n" + "=" * 78 + "\n" + label + "\n")
        blocks.append("Declared license: " + (license_expr or "not declared") + "\n")
        if source_url:
            blocks.append("Source form: " + source_url + "\n")
        for issue in issues:
            missing.append(label + ": " + issue)
        if not license_expr:
            missing.append(label + ": license declaration requires review")
        if not any(is_license for _, _, is_license in files):
            missing.append(label + ": no actual license text found")
        for filename, content, _ in files:
            count["texts"] += 1
            blocks.append("\n--- " + filename + " ---\n" + content.rstrip("\n") + "\n")

    for pkg in runtime_graph(metadata, "afterglow-desktop"):
        count["cargo"] += 1
        label = f"Cargo: {pkg['name']} {pkg['version']}"
        # Exact #40 lock uses only crates.io sources. Never read an arbitrary
        # package location from unexpectedly modified metadata.
        if not str(pkg.get("source", "")).startswith("registry+https://github.com/rust-lang/crates.io-index"):
            add(label, pkg.get("license"), [], ["nonstandard source requires review"])
            continue
        directory = Path(pkg["manifest_path"]).resolve().parent
        # Paths come from locked Cargo metadata; refuse non-registry manifests.
        if "registry" not in directory.parts or "src" not in directory.parts:
            add(label, pkg.get("license"), [], ["unexpected registry-source directory"])
            continue
        files, issues = legal_files(directory, pkg.get("license_file"))
        if not any(is_license for _, _, is_license in files):
            more, fallback_issues = upstream_fallback(pkg, directory, fetch_installer)
            files.extend(more)
            issues.extend(fallback_issues)
        source_url = f"https://static.crates.io/crates/{pkg['name']}/{pkg['name']}-{pkg['version']}.crate"
        add(label, pkg.get("license"), files, issues, source_url=source_url)

    ui = root / "apps" / "desktop-ui"
    node_root = ui / "node_modules"
    lock = json.loads((ui / "package-lock.json").read_text(encoding="utf-8"))
    # Vite's HTML-entry default includes its modulepreload polyfill; bundler
    # and transpiler helpers can also enter compiled JavaScript. Include the
    # exact installed tool licenses conservatively, not every dev dependency.
    generated_code_tools = {"node_modules/vite", "node_modules/rollup", "node_modules/esbuild"}
    for name in sorted(generated_code_tools - set(lock["packages"])):
        add(f"npm generated-code tool: {name.removeprefix('node_modules/')}", None, [], ["locked package missing"])
    for name, entry in sorted(lock["packages"].items()):
        if not name or (entry.get("dev") and name not in generated_code_tools):
            continue
        count["npm"] += 1
        kind = "npm generated-code tool" if name in generated_code_tools else "npm"
        label = f"{kind}: {name.removeprefix('node_modules/')} {entry.get('version', 'unknown')}"
        directory = ui / name
        if not name.startswith("node_modules/") or not in_directory(directory, node_root):
            add(label, entry.get("license"), [], ["unexpected package path"])
            continue
        try:
            manifest = json.loads((directory / "package.json").read_text(encoding="utf-8"))
        except (OSError, ValueError):
            add(label, entry.get("license"), [], ["installed package missing"])
            continue
        if manifest.get("version") != entry.get("version"):
            add(label, entry.get("license"), [], ["installed version differs from lock"])
            continue
        files, issues = legal_files(directory)
        add(label, manifest.get("license") or entry.get("license"), files, issues)

    count["installer"] += 1
    nsis_files = []
    nsis_issues = []
    if fetch_installer:
        try:
            nsis = download(NSIS_URL)
            if hashlib.sha1(nsis).hexdigest() != NSIS_SHA1:
                raise ValueError("official release digest does not match pinned Tauri bundler")
            nsis_files, archive_issues = archive_legal_files(nsis, legacy_windows=True)
            nsis_issues.extend(archive_issues)
        except (OSError, ValueError, UnicodeError, zipfile.BadZipFile, http.client.HTTPException) as exc:
            nsis_issues.append("official NSIS legal-file retrieval failed (" + type(exc).__name__ + ")")
    else:
        nsis_issues.append("official installer notice download not requested")
    add("Installer: NSIS 3.13 (including LZMA; upstream source: " + NSIS_SOURCE + ")",
        "zlib/libpng; bzip2; CPL-1.0 with upstream LZMA linking exception; see source",
        nsis_files, nsis_issues)

    count["installer"] += 1
    plugin_files = []
    plugin_issues = []
    if fetch_installer:
        try:
            plugin = download(PLUGIN_ARCHIVE_URL)
            if hashlib.sha256(plugin).hexdigest() != PLUGIN_SHA256:
                raise ValueError("official plugin digest does not match pinned Tauri bundler")
            files, archive_issues = archive_legal_files(plugin)
            plugin_files.extend(files)
            plugin_issues.extend(archive_issues)
        except (OSError, ValueError, UnicodeError, zipfile.BadZipFile, http.client.HTTPException) as exc:
            plugin_issues.append("official plugin archive notice retrieval failed (" + type(exc).__name__ + ")")
        try:
            mit = read_text(download(PLUGIN_MIT_URL, MAX_TEXT))
            if "Permission is hereby granted" not in mit:
                raise ValueError("unexpected tagged MIT license content")
            plugin_files.append(("official tagged LICENSE_MIT", mit, True))
        except (OSError, ValueError, UnicodeError, http.client.HTTPException) as exc:
            plugin_issues.append("official tagged plugin MIT text unavailable (" + type(exc).__name__ + ")")
    else:
        plugin_issues.append("official installer notice download not requested")
    add("Installer: nsis_tauri_utils 0.6.1 (upstream source: " + PLUGIN_SOURCE + ")",
        "MIT OR Apache-2.0", plugin_files, plugin_issues, source_url=PLUGIN_BUILD_SOURCE)

    # Exact released DLL closure from the upstream build log linked above,
    # tied to the checked plugin archive SHA. Do not resolve broad semver
    # ranges now or assume the application's Cargo graph covers the plugin.
    for name, version, digest in PLUGIN_DEPS:
        count["installer"] += 1
        url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        files, issues = [], []
        if fetch_installer:
            try:
                data = download(url)
                if hashlib.sha256(data).hexdigest() != digest:
                    raise ValueError("pinned crate digest mismatch")
                files, issues = crate_archive_legal_files(data, name, version)
            except (OSError, ValueError, UnicodeError, tarfile.TarError, http.client.HTTPException) as exc:
                issues.append("verified installer dependency notice unavailable (" + type(exc).__name__ + ")")
        else:
            issues.append("official installer-dependency notice download not requested")
        add(f"Installer dependency: {name} {version}", "MIT OR Apache-2.0",
            files, issues, source_url=url)

    # The SDK's static loader is redistributed inside the MSVC executable;
    # the Evergreen browser runtime itself is a separately licensed prerequisite.
    for pkg in runtime_graph(metadata, "afterglow-desktop"):
        if pkg["name"] == "webview2-com-sys":
            count["sdk"] += 1
            sdk_files, sdk_issues, sdk_source = webview2_sdk_notices(pkg, target, fetch_installer)
            add("Microsoft.Web.WebView2 SDK 1.0.3800.47 / x64 static loader",
                "BSD-3-Clause; separate SDK third-party notices", sdk_files, sdk_issues, source_url=sdk_source)
    count["toolchain"] += 1
    rust_files, rust_issues, rust_source = rust_toolchain_notices(root, target, fetch_installer)
    add("Rust toolchain / linked standard library", "MIT OR Apache-2.0; see additional notices",
        rust_files, rust_issues, source_url=rust_source)

    header = [
        "AFTERGLOW THIRD-PARTY NOTICE INVENTORY",
        "Target: " + target,
        "Afterglow project license: see accompanying LICENSE.txt.",
        "Scope: locked Cargo target closure (normal/build, excluding dev), installed npm runtime packages",
        "and selected generated-code build tools (Vite, Rollup, esbuild),",
        "inventoried NSIS installer components, Microsoft SDK loader, and installed Rust toolchain notices. This is a conservative text inventory, not a legal clearance.",
        "Microsoft Edge WebView2 Evergreen Runtime is a separately licensed Microsoft prerequisite;",
        "the installer downloads Microsoft's bootstrapper when needed and does not bundle a fixed browser.",
        "See https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution",
        "The project license does not license third-party lyrics, artwork, or media.",
        "Counts: " + ", ".join(f"{k}={v}" for k, v in count.items()),
        ("PUBLIC BINARY PUBLICATION STATUS: INCOMPLETE — DO NOT PUBLICLY DISTRIBUTE THIS BUILD"
         if missing else "PUBLIC BINARY PUBLICATION STATUS: INVENTORY GENERATED — MANUAL LICENSE REVIEW REQUIRED"),
        "",
    ]
    if missing:
        header.extend(["Unresolved notice sources (resolve before public binary publication):",
                       *(" - " + issue for issue in sorted(set(missing))), ""])
    return "\n".join(header) + "\n" + "".join(blocks), sorted(set(missing)), count


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=TARGET, choices=[TARGET])
    parser.add_argument("--output", type=Path, default=ROOT / "dist-release" / "THIRD_PARTY_NOTICES.txt")
    parser.add_argument("--strict", action="store_true", help="refuse unresolved notice sources (public binary gate)")
    parser.add_argument("--skip-installer-downloads", action="store_true", help="offline review only; flags installer notices")
    args = parser.parse_args()
    try:
        # Cargo metadata may need registry manifests for additional target
        # packages even with --filter-platform. Allow only the original frozen
        # crates.io source in the lockfile, then permit Cargo to fetch those
        # exact locked sources if its cache is incomplete.
        lock_sources = re.findall(r'^source = "([^"]+)"$', (ROOT / "Cargo.lock").read_text(encoding="utf-8"), re.M)
        if not lock_sources or any(src != "registry+https://github.com/rust-lang/crates.io-index" for src in lock_sources):
            raise ValueError("non-crates.io lock source requires review")
        run = subprocess.run(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", args.target],
            cwd=ROOT, check=True, capture_output=True, encoding="utf-8",
        )
        metadata = json.loads(run.stdout)
        text, missing, count = collect(ROOT, metadata, args.target, not args.skip_installer_downloads)
        if count["cargo"] == 0 or count["npm"] == 0 or count["texts"] == 0:
            raise ValueError("empty dependency inventory")
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(text, encoding="utf-8", newline="\n")
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as exc:
        print("Notice inventory failed (" + type(exc).__name__ + "); run locked dependency fetch/npm ci first.", file=sys.stderr)
        return 1
    print("Notice inventory: " + ", ".join(f"{k}={v}" for k, v in count.items()) + f"; unresolved={len(missing)}")
    if missing:
        print("WARNING: PUBLIC BINARY PUBLICATION BLOCKED pending review of unresolved notice sources.")
        # Emit only the same relative/categorical labels already written into
        # the notice inventory, without raw exception strings or local paths.
        for issue in missing:
            safe = " ".join(issue.split())[:500]
            print("  Unresolved notice: " + safe)
    return 2 if args.strict and missing else 0


if __name__ == "__main__":
    raise SystemExit(main())
