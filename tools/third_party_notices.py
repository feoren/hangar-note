"""Writes THIRD_PARTY_NOTICES.md: every third-party package the Windows and the Linux app ship, with
its version, license, copyright lines and license text (ADR 0026, ADR 0035).

Usage:
  py -3 tools/third_party_notices.py                 # write THIRD_PARTY_NOTICES.md
  py -3 tools/third_party_notices.py --check         # build it again in memory, fail if the file differs
  py -3 tools/third_party_notices.py --check-locks   # offline: fail if the file does not match
                                                     # src-tauri/Cargo.lock and pnpm-lock.yaml

What it lists:
  Rust   the crates of src-tauri/Cargo.lock that the x86_64-pc-windows-msvc or the
         x86_64-unknown-linux-gnu build links (TARGETS, the same list as `targets` in
         tools/third_party_notices.toml), without development and build-only crates, as
         cargo-about finds them with its settings in that file. The system libraries an AppImage
         bundles (GTK, WebKitGTK and the like) are not crates; their license texts and source
         notices are an open point of ADR 0035. Hangar Note's own crates and the crates under vendor/
         (copies of Hangar's code by the same author, MIT; `publish = false`) are left out.
  npm    the production packages of pnpm-lock.yaml (`pnpm licenses list --prod --json`), checked
         against the production closure read from the lock file itself.

Needs for writing and --check: cargo-about 0.9 (`cargo install cargo-about --locked`), the crates
of src-tauri/Cargo.lock in Cargo's registry (`cargo fetch --locked --manifest-path
src-tauri/Cargo.toml`) and node_modules (`pnpm install --frozen-lockfile`). cargo-about runs with
--frozen, so it reads only local files and never asks a web service: the same inputs give the same
file. --check-locks needs nothing but Python 3.11 and runs in CI and in
`py -3 -m unittest discover tools`.

The file is deterministic: packages sorted by name and version, each license text once with the
packages that use it, line endings LF, no dates. Before it is written, the text is checked for
local paths (the repository, the home folder, Cargo's home), so none can leak into the public
file. Programs run as an argv list, never through a shell string.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.md"
CARGO_MANIFEST = ROOT / "src-tauri" / "Cargo.toml"
CARGO_LOCK = ROOT / "src-tauri" / "Cargo.lock"
PNPM_LOCK = ROOT / "pnpm-lock.yaml"
ABOUT_CONFIG = ROOT / "tools" / "third_party_notices.toml"
# The platforms the app is built for; `targets` of ABOUT_CONFIG must name exactly these.
TARGETS = ("x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu")
# The cargo-about line whose license detection the file was built with; another one may find other
# texts, so --check would fail for a reason that is not a dependency change.
ABOUT_SERIES = "0.9."

RUST_HEADING = "## Rust crates"
NPM_HEADING = "## npm packages"
TEXTS_HEADING = "## License texts"
FINGERPRINT_LINE = re.compile(r"^Cargo\.lock fingerprint: `([0-9a-f]{64})`$")
# crates.io and npm names; anything else would need escaping in a heading and is refused.
PACKAGE_NAME = re.compile(r"^(?:@[a-z0-9][a-z0-9._~-]*/)?[A-Za-z0-9][A-Za-z0-9._~-]*$")
VERSION = re.compile(r"^[0-9A-Za-z.+-]+$")

# Files whose text is a license, a copyright statement or a notice to pass on.
LICENSE_FILE = re.compile(r"^(?:licen[cs]e|copying|unlicense)(?:[._-].*)?$", re.IGNORECASE)
NOTICE_FILE = re.compile(r"^(?:notice|copyright)(?:[._-].*)?$", re.IGNORECASE)
MAX_FILE_BYTES = 1024 * 1024

# A copyright line starts with "Copyright" and a name, a year or a (c) ("Copyright Mathias Bynens"
# has no year), with "(c)" and a year, or with "©". A license sentence that a line break happens
# to start with "(c)" or a lower case "copyright" is not one; sentences about copyright that start
# with "Copyright" are left out by COPYRIGHT_PROSE.
COPYRIGHT_START = re.compile(r"^(?:(?:Copyright|COPYRIGHT)[:\s]+\S|\([cC]\)\s*\d|©)")
# Template lines of license texts ("Copyright [yyyy] [name of copyright owner]") and sentences that
# only talk about copyright.
COPYRIGHT_PLACEHOLDER = re.compile(
    r"\[yyyy\]|\{yyyy\}|<year>|\[year\]|\{year\}|\[name of copyright owner\]|<copyright holders?>|<owner>",
    re.IGNORECASE,
)
COPYRIGHT_PROSE = re.compile(
    r"^copyright\s+(?:notices?|licen[cs]es?|owners?|holders?|statements?|and\b|law\b|protection)",
    re.IGNORECASE,
)
MAX_COPYRIGHT_LENGTH = 300

# Code a crate carries inside and compiles into the app under a license of its own, which its own
# metadata does not name: whisper.cpp and the ggml tree within it (local dictation, ADR 0049).
# Each file must be there, so a new version of the crate cannot drop the notice unseen.
BUNDLED_LICENSES = {"whisper-rs-sys": (("whisper.cpp and ggml (MIT)", "whisper.cpp/LICENSE"),)}

# Fingerprints of the license texts packages ship: to pick the right file of an npm package with
# several, and a crate's own file where cargo-about fell back to the standard text.
TEXT_MARKERS = (
    ("Apache-2.0", ("apache license", "version 2.0")),
    ("MPL-2.0", ("mozilla public license", "2.0")),
    ("PSF-2.0", ("python software foundation license version 2",)),
    ("BSL-1.0", ("boost software license",)),
    # The fonts of the notes (ADR 0042). Before MIT, whose grant its text repeats word for word.
    ("OFL-1.1", ("sil open font license", "version 1.1")),
    ("ISC", ("permission to use, copy, modify, and/or distribute this software for any purpose",)),
    ("MIT", ("permission is hereby granted, free of charge",)),
    ("BSD-3-Clause", ("redistribution and use in source and binary forms", "endorse or promote")),
    ("BSD-2-Clause", ("redistribution and use in source and binary forms",)),
    ("Zlib", ("this software is provided 'as-is'",)),
    ("CC0-1.0", ("creative commons", "cc0 1.0 universal")),
    ("0BSD", ("permission to use, copy, modify, and/or distribute this software for any purpose", "without fee")),
)


class NoticesError(Exception):
    """A reason the file cannot be built; printed as is."""


@dataclass(frozen=True)
class Text:
    """One license text. `standard`: the license's standard text, as the package ships none."""

    license: str
    body: str
    standard: bool = False


@dataclass
class Package:
    ecosystem: str
    name: str
    version: str
    declared: str
    used: tuple[str, ...]
    texts: list[Text]
    copyright: list[str]
    authors: list[str]
    notices: list[tuple[str, str]] = field(default_factory=list)
    sources: list[str] = field(default_factory=list)


# ---------------------------------------------------------------------------------------------
# Text helpers


def normalize_text(raw: str) -> str:
    """LF line endings, no byte order mark, no trailing spaces, no blank lines around the text.
    Only whitespace changes; the words stay exactly as the package ships them."""
    text = raw.lstrip("﻿").replace("\r\n", "\n").replace("\r", "\n")
    lines = [line.rstrip() for line in text.split("\n")]
    while lines and not lines[0]:
        lines.pop(0)
    while lines and not lines[-1]:
        lines.pop()
    return "\n".join(lines)


def copyright_lines(texts: list[str]) -> list[str]:
    """The copyright lines of `texts` in the order they appear, each once."""
    found: list[str] = []
    for text in texts:
        for line in text.split("\n"):
            line = " ".join(line.split())
            if not COPYRIGHT_START.match(line) or COPYRIGHT_PLACEHOLDER.search(line):
                continue
            if COPYRIGHT_PROSE.match(line) or len(line) > MAX_COPYRIGHT_LENGTH:
                continue
            if line not in found:
                found.append(line)
    return found


def plain_authors(authors: list[str]) -> list[str]:
    """Author names without the e-mail and web addresses package metadata often adds."""
    names = []
    for author in authors:
        name = re.sub(r"\s*<[^>]*>|\s*\([^)]*\)", "", author).strip()
        if name and name not in names:
            names.append(name)
    return names


def md_escape(text: str) -> str:
    """`text` as literal Markdown inline text."""
    return re.sub(r"([\\`*_\[\]<>#|!~])", r"\\\1", text)


def fenced(body: str) -> str:
    """`body` as a code block whose fence is longer than any backtick run inside it."""
    longest = max((len(run) for run in re.findall(r"`+", body)), default=0)
    fence = "`" * max(3, longest + 1)
    return "%stext\n%s\n%s" % (fence, body, fence)


def anchor(heading: str) -> str:
    """The id GitHub gives a heading: lower case, punctuation dropped, spaces as hyphens."""
    return re.sub(r"[^\w\- ]", "", heading.strip().lower()).replace(" ", "-")


def version_key(version: str) -> tuple:
    """Sorts 0.10 after 0.9 and a pre-release before its release."""
    core, _, pre = version.partition("-")
    numbers = tuple(int(part) if part.isdigit() else -1 for part in core.split("+")[0].split("."))
    return numbers, pre == "", pre


def package_key(package: Package) -> tuple:
    return package.name.lower(), package.name, version_key(package.version)


def https_url(raw: object) -> str | None:
    """A repository field as an https URL, or None when it is no such address."""
    if isinstance(raw, dict):
        raw = raw.get("url")
    if not isinstance(raw, str):
        return None
    url = raw.strip()
    shorthand = re.match(r"^(?:github:)?([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)$", url)
    if shorthand:
        url = "https://github.com/" + shorthand.group(1)
    url = re.sub(r"^git\+", "", url)
    url = re.sub(r"^git://", "https://", url)
    url = url.split("#", 1)[0]
    if url.endswith(".git"):
        url = url[: -len(".git")]
    if not re.match(r"^https://[A-Za-z0-9.-]+(?:/[^\s<>]*)?$", url):
        return None
    return url.rstrip("/")


def _lstat(path: Path) -> os.stat_result:
    """The status of `path` itself, a link not followed. A seam for the tests: Windows creates
    symbolic links only in developer mode."""
    return path.lstat()


def is_link(path: Path) -> bool:
    return stat.S_ISLNK(_lstat(path).st_mode)


def read_small(path: Path) -> str:
    """A regular file of a package, at most MAX_FILE_BYTES. A link is refused, so a package cannot
    carry a file from elsewhere on this machine into the public notices."""
    if not stat.S_ISREG(_lstat(path).st_mode):
        raise NoticesError("%s is not a regular file (a link?)" % path.name)
    with path.open("rb") as handle:
        data = handle.read(MAX_FILE_BYTES + 1)
    if len(data) > MAX_FILE_BYTES:
        raise NoticesError("%s is larger than %d bytes" % (path.name, MAX_FILE_BYTES))
    return data.decode("utf-8", errors="replace")


def package_files(folder: Path, pattern: re.Pattern[str]) -> list[Path]:
    """The files at the top of a package whose names match `pattern`, by name. A link with such a
    name fails the run instead of being followed or silently left out."""
    found = []
    for entry in sorted(folder.iterdir(), key=lambda p: p.name):
        if not pattern.match(entry.name):
            continue
        if is_link(entry):
            raise NoticesError("%s in %s is a link; refusing to follow it" % (entry.name, folder.name))
        if entry.is_file():
            found.append(entry)
    return found


def inside(folder: Path, base: Path) -> bool:
    """Whether `folder`, links resolved, lies in `base`."""
    resolved, root = folder.resolve(), base.resolve()
    return resolved == root or root in resolved.parents


def package_folder(folder: Path, base: Path, what: str) -> Path:
    """`folder` if it lies in `base` (Cargo's registry, the repository's node_modules), else a
    failure: only those places hold the packages the app is built from."""
    if not inside(folder, base):
        raise NoticesError("%s lies outside %s; refusing to read it" % (what, base.name))
    return folder


def notice_files(folder: Path) -> list[tuple[str, str]]:
    """NOTICE and COPYRIGHT files at the top of a package, by name."""
    found = []
    for entry in package_files(folder, NOTICE_FILE):
        body = normalize_text(read_small(entry))
        if body:
            found.append((entry.name, body))
    return found


# ---------------------------------------------------------------------------------------------
# Lock files (offline, no third-party module)


def bundled_notices(name: str, folder: Path) -> list[tuple[str, str]]:
    """The license files of the code `name` bundles (BUNDLED_LICENSES), each under its title."""
    found = []
    for title, relative in BUNDLED_LICENSES.get(name, ()):
        entry = folder / relative
        body = normalize_text(read_small(entry)) if entry.is_file() else ""
        if not body:
            raise NoticesError("crate %s ships no %s" % (name, relative))
        found.append((title, body))
    return found


def cargo_lock_registry(text: str) -> set[tuple[str, str]]:
    """(name, version) of every package Cargo.lock takes from a registry."""
    lock = tomllib.loads(text)
    return {
        (package["name"], package["version"])
        for package in lock.get("package", [])
        if str(package.get("source", "")).startswith("registry+")
    }


def cargo_lock_fingerprint(text: str) -> str:
    """SHA-256 over what Cargo.lock says about third-party code: each package's name, source,
    checksum and dependencies, and the version of every package that is not local. The version of
    Hangar Note's own crates is left out, since the release script changes it with every release."""
    lock = tomllib.loads(text)
    rows = []
    for package in lock.get("package", []):
        local = "source" not in package
        rows.append(
            json.dumps(
                [
                    package["name"],
                    "" if local else package["version"],
                    package.get("source", ""),
                    package.get("checksum", ""),
                    sorted(package.get("dependencies", [])),
                ],
                ensure_ascii=True,
            )
        )
    rows.sort()
    return hashlib.sha256("\n".join(rows).encode("utf-8")).hexdigest()


def _yaml_key(content: str) -> tuple[str, str]:
    """Splits `key: value` of a YAML mapping line; the key may be quoted."""
    if content[:1] in ("'", '"'):
        quote = content[0]
        index = 1
        while True:
            end = content.find(quote, index)
            if end < 0:
                raise ValueError("unterminated key: %r" % content)
            if quote == "'" and content.startswith("''", end):
                index = end + 2
                continue
            break
        key = content[1:end].replace("''", "'") if quote == "'" else json.loads(content[: end + 1])
        rest = content[end + 1 :]
    else:
        match = re.match(r"^([^:]+?):(?=\s|$)", content)
        if not match:
            raise ValueError("no key: %r" % content)
        key, rest = match.group(1), content[match.end(1) :]
    if not rest.startswith(":"):
        raise ValueError("no colon after the key: %r" % content)
    return key, rest[1:].strip()


def _yaml_value(raw: str) -> object:
    if raw == "{}":
        return {}
    if len(raw) >= 2 and raw[0] == raw[-1] == "'":
        return raw[1:-1].replace("''", "'")
    if len(raw) >= 2 and raw[0] == raw[-1] == '"':
        return json.loads(raw)
    return raw


def _yaml_document(lines: list[str]) -> dict:
    """The mappings of one pnpm lock document. Sequence items and flow values other than `{}`
    stay raw strings or are skipped; the lock file's own reader needs only the mappings."""
    root: dict = {}
    stack: list[tuple[int, dict]] = [(-1, root)]
    for line in lines:
        content = line.strip()
        if not content or content.startswith("#") or content.startswith("- "):
            continue
        indent = len(line) - len(line.lstrip(" "))
        while stack[-1][0] >= indent:
            stack.pop()
        key, value = _yaml_key(content)
        parent = stack[-1][1]
        if value == "":
            child: dict = {}
            parent[key] = child
            stack.append((indent, child))
        else:
            parent[key] = _yaml_value(value)
    return root


def pnpm_production(text: str) -> set[tuple[str, str]]:
    """(name, version) of every package the root importer's production dependencies pull in,
    from a pnpm lock file version 9 (which may start with pnpm's own environment document)."""
    documents: list[list[str]] = [[]]
    for line in text.replace("\r\n", "\n").split("\n"):
        if line == "---":
            documents.append([])
        else:
            documents[-1].append(line)
    projects = []
    for lines in documents:
        if not any(line.strip() for line in lines):
            continue
        document = _yaml_document(lines)
        importer = document.get("importers", {}).get(".", {})
        if isinstance(importer, dict) and "dependencies" in importer:
            projects.append((document, importer))
    if len(projects) != 1:
        raise NoticesError("pnpm-lock.yaml: expected one importer with production dependencies")
    document, importer = projects[0]
    snapshots = document.get("snapshots", {})
    todo = []
    for section in ("dependencies", "optionalDependencies"):
        for name, spec in (importer.get(section) or {}).items():
            if not isinstance(spec, dict) or not isinstance(spec.get("version"), str):
                raise NoticesError("pnpm-lock.yaml: no version for %s" % name)
            todo.append((name, spec["version"]))
    found: set[tuple[str, str]] = set()
    seen: set[str] = set()
    while todo:
        name, reference = todo.pop()
        alias = re.match(r"^(@?[^@(]+)@(\d[^(]*)(\(.*\))?$", reference)
        if alias:
            name, key = alias.group(1), reference
        else:
            key = "%s@%s" % (name, reference)
        if key in seen:
            continue
        seen.add(key)
        if reference.startswith(("link:", "file:", "workspace:")):
            raise NoticesError("pnpm-lock.yaml: %s is not a registry package (%s)" % (name, reference))
        version = key[len(name) + 1 :].split("(", 1)[0]
        found.add((name, version))
        snapshot = snapshots.get(key)
        if not isinstance(snapshot, dict):
            raise NoticesError("pnpm-lock.yaml: no snapshot %s" % key)
        for section in ("dependencies", "optionalDependencies"):
            for dependency, dependency_reference in (snapshot.get(section) or {}).items():
                todo.append((dependency, str(dependency_reference)))
    return found


# ---------------------------------------------------------------------------------------------
# Reading the generated file


def listed_packages(notices: str) -> tuple[dict[str, list[tuple[str, str]]], str | None]:
    """The (name, version) headings under the Rust and npm sections and the Cargo.lock
    fingerprint the file was built for."""
    listed: dict[str, list[tuple[str, str]]] = {RUST_HEADING: [], NPM_HEADING: []}
    section = None
    fingerprint = None
    for line in notices.split("\n"):
        if line.startswith("## "):
            section = line if line in listed else None
            continue
        match = FINGERPRINT_LINE.match(line)
        if match:
            fingerprint = match.group(1)
        if section and line.startswith("### "):
            name, _, version = line[4:].rpartition(" ")
            listed[section].append((name, version))
    return listed, fingerprint


def lock_problems(notices: str, cargo_lock: str, pnpm_lock: str) -> list[str]:
    """Why THIRD_PARTY_NOTICES.md does not match the lock files; empty when it does."""
    problems = []
    listed, fingerprint = listed_packages(notices)
    rust, npm = listed[RUST_HEADING], listed[NPM_HEADING]
    if not rust or not npm:
        problems.append("the Rust or the npm section lists no package")
    if fingerprint is None:
        problems.append("the file names no Cargo.lock fingerprint")
    elif fingerprint != cargo_lock_fingerprint(cargo_lock):
        problems.append("src-tauri/Cargo.lock changed since the file was generated")
    for section, packages in ((RUST_HEADING, rust), (NPM_HEADING, npm)):
        if len(set(packages)) != len(packages):
            problems.append("%s lists a package twice" % section[3:])
    registry = cargo_lock_registry(cargo_lock)
    for name, version in sorted(set(rust) - registry):
        problems.append("Rust crate %s %s is not in src-tauri/Cargo.lock" % (name, version))
    production = pnpm_production(pnpm_lock)
    for name, version in sorted(set(npm) - production):
        problems.append("npm package %s %s is not a production package of pnpm-lock.yaml" % (name, version))
    for name, version in sorted(production - set(npm)):
        problems.append("npm package %s %s of pnpm-lock.yaml is missing" % (name, version))
    return problems


# ---------------------------------------------------------------------------------------------
# Collecting the packages


def find_program(name: str) -> str:
    """The program `name` from PATH, never one from inside the repository."""
    found = shutil.which(name)
    if found is None:
        raise NoticesError("%s not found on PATH" % name)
    path = Path(found).resolve()
    if path == ROOT or ROOT in path.parents:
        raise NoticesError("refusing %s from inside the repository: %s" % (name, path))
    return str(path)


def run_json(argv: list[str], hint: str) -> object:
    result = subprocess.run(argv, cwd=ROOT, capture_output=True, check=False)
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", errors="replace").strip().splitlines()[-5:]
        raise NoticesError("%s failed (%s):\n%s" % (Path(argv[0]).name, hint, "\n".join(detail)))
    try:
        return json.loads(result.stdout.decode("utf-8"))
    except ValueError as error:
        raise NoticesError("%s gave no JSON: %s" % (Path(argv[0]).name, error)) from error


def accepted_licenses() -> list[str]:
    """cargo-about's `accepted` list, most preferred first; also the npm packages' choice."""
    accepted = tomllib.loads(ABOUT_CONFIG.read_text(encoding="utf-8")).get("accepted")
    if not isinstance(accepted, list) or not all(isinstance(item, str) for item in accepted):
        raise NoticesError("%s has no accepted list" % ABOUT_CONFIG.name)
    return accepted


def cargo_about_json() -> dict:
    cargo = find_program("cargo")
    version = subprocess.run([cargo, "about", "--version"], capture_output=True, check=False)
    words = version.stdout.decode("utf-8", errors="replace").split()
    if version.returncode != 0 or len(words) < 2 or not words[-1].startswith(ABOUT_SERIES):
        raise NoticesError("cargo-about %sx is needed (cargo install cargo-about --locked)" % ABOUT_SERIES)
    targets = tomllib.loads(ABOUT_CONFIG.read_text(encoding="utf-8")).get("targets")
    if targets != list(TARGETS):
        raise NoticesError("%s must list the targets %s" % (ABOUT_CONFIG.name, ", ".join(TARGETS)))
    about = run_json(
        [
            cargo,
            "about",
            "generate",
            "--format",
            "json",
            "--frozen",
            "--fail",
            "--config",
            str(ABOUT_CONFIG),
            "--manifest-path",
            str(CARGO_MANIFEST),
        ],
        "are the crates fetched? cargo fetch --locked --manifest-path src-tauri/Cargo.toml",
    )
    if not isinstance(about, dict):
        raise NoticesError("cargo-about gave no object")
    return about


def declared_expression(raw: object) -> str:
    return " ".join(str(raw or "").replace("/", " OR ").split())


def rust_packages(about: dict, preference: list[str] | None = None) -> list[Package]:
    """The crates of cargo-about's answer with the texts of the licenses it chose for each.

    cargo-about also reports license headers it finds in source files further down a crate (ring
    has a dozen); a text from a file at the top of the crate wins over those. Where cargo-about
    has only the standard text, the crate's own license file is used if one reads as that license;
    failing that, for a choice (OR) another accepted alternative whose file the crate ships
    (`preference`, cargo-about's accepted list). Only then is the standard text left."""
    if preference is None:
        preference = accepted_licenses()
    texts_by_crate: dict[str, list[tuple[str, str, str | None]]] = {}
    for license_entry in about.get("licenses", []):
        for user in license_entry.get("used_by", []):
            texts_by_crate.setdefault(user["crate"]["id"], []).append(
                (license_entry["id"], license_entry["text"], license_entry.get("source_path"))
            )
    packages = []
    registry = cargo_home() / "registry"
    for entry in about.get("crates", []):
        crate = entry["package"]
        folder = package_folder(Path(crate["manifest_path"]).parent, registry, "crate %s" % crate["name"])
        found = texts_by_crate.get(crate["id"], [])
        if not found:
            raise NoticesError("cargo-about found no license text for %s %s" % (crate["name"], crate["version"]))
        used = tuple(sorted({license_id for license_id, _, _ in found}))
        texts: list[Text] = []
        for license_id in used:
            own = [(text, source) for lid, text, source in found if lid == license_id and source]
            top = [(text, source) for text, source in own if Path(source).parent == folder]
            chosen = [license_file_text(text, Path(source), registry) for text, source in top or own]
            if not chosen:
                # cargo-about gives the standard text also for crates that do ship the license's
                # file, where its detection stays below the threshold (the windows-rs crates'
                # `license-mit`, several tauri plugins). That file is the crate's own text, with its
                # copyright line; the standard text is left only where no file matches.
                chosen = own_license_files(folder, license_id)
            if chosen:
                texts.extend(Text(license_id, normalize_text(text)) for text in chosen)
            else:
                standard = [text for lid, text, source in found if lid == license_id and not source]
                texts.extend(Text(license_id, normalize_text(text), standard=True) for text in standard[:1])
        declared = declared_expression(entry.get("license") or crate.get("license"))
        if len(used) == 1 and all(text.standard for text in texts):
            alternative = shipped_alternative(folder, declared, used[0], preference)
            if alternative is not None:
                used = (alternative[0],)
                texts = [Text(alternative[0], normalize_text(body)) for body in alternative[1]]
        texts = sorted(set(texts), key=lambda text: (text.license, text.body))
        notices = notice_files(folder) + bundled_notices(crate["name"], folder)
        own_texts = [text.body for text in texts if not text.standard] + [body for _, body in notices]
        sources = [url for url in (https_url(crate.get("repository")),) if url]
        sources.append("https://crates.io/crates/%s/%s" % (crate["name"], crate["version"]))
        packages.append(
            Package(
                ecosystem="rust",
                name=crate["name"],
                version=crate["version"],
                declared=declared,
                used=used,
                texts=texts,
                copyright=copyright_lines(own_texts),
                authors=plain_authors(list(crate.get("authors") or [])),
                notices=notices,
                sources=sources,
            )
        )
    return packages


def license_file_text(reported: str, source: Path, registry: Path) -> str:
    """The text of the license file cargo-about named, read again here rather than taken from its
    answer: cargo-about follows links, and a text it reports from anywhere must not reach the public
    file. The file must lie in Cargo's registry (another crate's file is fine: cargo-about reports
    a text once for every crate that ships it word for word), be a regular file, and hold exactly
    the text reported. A header cargo-about cut from a source file fails here instead of putting
    the whole source file into the notices."""
    package_folder(source.parent, registry, "license file %s" % source.name)
    body = read_small(source)
    if normalize_text(body) != normalize_text(reported):
        raise NoticesError("%s is not the license text cargo-about reported for it" % source.name)
    return body


def classify(text: str) -> str | None:
    """The SPDX id of a license text a package ships, by its characteristic sentences."""
    lowered = " ".join(text.lower().split())
    for license_id, markers in TEXT_MARKERS:
        if all(marker in lowered for marker in markers):
            return license_id
    return None


def shipped_alternative(
    folder: Path, declared: str, chosen: str, preference: list[str]
) -> tuple[str, list[str]] | None:
    """For a plain choice (`A OR B`) whose chosen license the crate ships no file of: the first
    other accepted alternative, in `preference` order, whose file it does ship, with its texts.
    brotli-decompressor ("BSD-3-Clause/MIT") ships only its BSD text with Dropbox's copyright,
    dunce ("CC0-1.0 OR MIT-0 OR Apache-2.0") only CC0."""
    expression = declared.strip()
    while expression.startswith("(") and expression.endswith(")"):
        expression = expression[1:-1].strip()
    if " OR " not in expression or any(word in expression for word in (" AND ", " WITH ", "(")):
        return None
    options = [part.strip() for part in expression.split(" OR ")]
    for option in [item for item in preference if item in options and item != chosen]:
        texts = own_license_files(folder, option)
        if texts:
            return option, texts
    return None


def own_license_files(folder: Path, license_id: str) -> list[str]:
    """The texts of the license files at the top of a package that read as `license_id`."""
    texts = []
    for entry in package_files(folder, LICENSE_FILE):
        body = read_small(entry)
        if classify(body) == license_id:
            texts.append(body)
    return texts


def choose_licenses(expression: str, available: set[str], preference: list[str]) -> tuple[str, ...]:
    """The licenses of `expression` Hangar Note uses: all of an AND, one of an OR (the most
    preferred whose text the package ships)."""
    expression = expression.strip()
    while expression.startswith("(") and expression.endswith(")"):
        expression = expression[1:-1].strip()
    if "(" in expression or (" AND " in expression and " OR " in expression):
        raise NoticesError("license expression too complex for npm: %s" % expression)
    if " OR " in expression:
        options = [part.strip() for part in expression.split(" OR ")]
        ranked = [item for item in preference if item in options] + [item for item in options if item not in preference]
        for option in ranked:
            if option in available:
                return (option,)
        raise NoticesError("no license text for any of: %s" % expression)
    return tuple(part.strip() for part in expression.split(" AND "))


def npm_package(name: str, version: str, folder: Path, declared: str, preference: list[str]) -> Package:
    folder = package_folder(folder, ROOT / "node_modules", "npm package %s" % name)
    manifest = json.loads(read_small(folder / "package.json"))
    files = package_files(folder, LICENSE_FILE)
    bodies = [(normalize_text(read_small(entry)), entry.name) for entry in files]
    bodies = [(body, file_name) for body, file_name in bodies if body]
    classified = [(classify(body), body) for body, _ in bodies]
    used = choose_licenses(declared, {license_id for license_id, _ in classified if license_id}, preference)
    texts = []
    for license_id in used:
        matching = [body for found, body in classified if found == license_id]
        if not matching and len(used) == 1 and len(classified) == 1 and classified[0][0] is None:
            matching = [classified[0][1]]
        if not matching:
            raise NoticesError("npm package %s %s ships no %s text" % (name, version, license_id))
        texts.extend(Text(license_id, body) for body in matching)
    notices = notice_files(folder)
    author = manifest.get("author")
    authors = [author.get("name", "")] if isinstance(author, dict) else [author] if isinstance(author, str) else []
    sources = [url for url in (https_url(manifest.get("repository")),) if url]
    sources.append("https://www.npmjs.com/package/%s/v/%s" % (name, version))
    return Package(
        ecosystem="npm",
        name=name,
        version=version,
        declared=" ".join(declared.split()),
        used=used,
        texts=sorted(set(texts), key=lambda text: (text.license, text.body)),
        copyright=copyright_lines([text.body for text in texts] + [body for _, body in notices]),
        authors=plain_authors(authors),
        notices=notices,
        sources=sources,
    )


def npm_packages(listing: dict, production: set[tuple[str, str]], preference: list[str]) -> list[Package]:
    packages = []
    seen = set()
    for declared, entries in listing.items():
        for entry in entries:
            for version, path in zip(entry["versions"], entry["paths"], strict=True):
                seen.add((entry["name"], version))
                packages.append(npm_package(entry["name"], version, Path(path), declared, preference))
    if seen != production:
        raise NoticesError(
            "pnpm licenses and pnpm-lock.yaml disagree (run pnpm install --frozen-lockfile): %s"
            % sorted(seen ^ production)
        )
    return packages


# ---------------------------------------------------------------------------------------------
# Writing


def license_line(package: Package) -> str:
    declared = package.declared or "not declared"
    if " OR " in declared:
        return "%s, used under %s" % (declared, " and ".join(package.used))
    return declared


def render(rust: list[Package], npm: list[Package], fingerprint: str) -> str:
    """THIRD_PARTY_NOTICES.md for these packages; the same packages in any order give the same text."""
    rust = sorted(rust, key=package_key)
    npm = sorted(npm, key=package_key)
    everything = rust + npm
    for package in everything:
        if not PACKAGE_NAME.match(package.name) or not VERSION.match(package.version):
            raise NoticesError("unexpected package name or version: %r %r" % (package.name, package.version))

    # Each distinct text once, numbered per license in a stable order.
    users: dict[Text, list[Package]] = {}
    for package in everything:
        for text in package.texts:
            users.setdefault(text, []).append(package)
    order = sorted(users, key=lambda text: (text.license, text.standard, package_key(users[text][0]), text.body))
    names: dict[Text, str] = {}
    counters: dict[str, int] = {}
    for text in order:
        counters[text.license] = counters.get(text.license, 0) + 1
        names[text] = "%s %d" % (text.license, counters[text.license])

    out = [
        "# Third-party notices",
        "",
        # Each paragraph is one line: the app renders single line breaks as breaks.
        "Hangar Note is under the MIT License (see LICENSE). It includes the third-party software"
        " listed below. Each package is named with its version, the license its authors declare, the"
        " copyright lines found in its license and notice files, where its source code is, and the"
        " text of the license Hangar Note uses it under. Where a package offers a choice of licenses"
        " (OR), the one used is named. Each license text appears once, with the packages that use it.",
        "",
        "Hangar Note's own crates and the crates under vendor/ (copies of Hangar's code by the same"
        " author, under the MIT License) are not listed.",
        "",
        "## Summary",
        "",
        "%d Rust crates and %d npm packages." % (len(rust), len(npm)),
        "",
        "| License | Rust crates | npm packages |",
        "| --- | ---: | ---: |",
    ]
    counts: dict[str, list[int]] = {}
    for package in everything:
        for license_id in package.used:
            counts.setdefault(license_id, [0, 0])[0 if package.ecosystem == "rust" else 1] += 1
    for license_id, (in_rust, in_npm) in sorted(counts.items(), key=lambda item: (-sum(item[1]), item[0])):
        out.append("| %s | %d | %d |" % (license_id, in_rust, in_npm))

    mpl = [package for package in everything if "MPL-2.0" in package.used]
    if mpl:
        out += [
            "",
            "## Source code of the MPL-2.0 packages",
            "",
            "These packages are under the Mozilla Public License 2.0. Hangar Note uses them"
            " unmodified; their source code is available at the addresses below.",
            "",
        ]
        for package in mpl:
            out.append("- %s %s: %s" % (package.name, package.version, ", ".join("<%s>" % url for url in package.sources)))

    for heading, packages in ((RUST_HEADING, rust), (NPM_HEADING, npm)):
        out += ["", heading]
        for package in packages:
            out += ["", "### %s %s" % (package.name, package.version), ""]
            out.append("- License: %s" % md_escape(license_line(package)))
            if package.copyright:
                out += ["- %s" % md_escape(line) for line in package.copyright]
            elif package.authors:
                out.append(
                    "- Authors: %s (no copyright line in the package's files)"
                    % md_escape(", ".join(package.authors))
                )
            else:
                out.append("- Copyright: not named in the package's files; see its source")
            out.append("- Source: %s" % ", ".join("<%s>" % url for url in package.sources))
            links = ", ".join("[%s](#%s)" % (names[text], anchor(names[text])) for text in package.texts)
            out.append("- License text: %s" % links)
            for file_name, body in package.notices:
                out += ["", "Notice file %s:" % md_escape(file_name), "", fenced(body)]

    out += ["", TEXTS_HEADING]
    for text in order:
        used_by = ", ".join("%s %s" % (package.name, package.version) for package in users[text])
        out += ["", "### %s" % names[text], "", "Used by: %s" % md_escape(used_by)]
        if text.standard:
            out += [
                "",
                "The license's standard text, as these packages ship no license file of their own;"
                " its placeholders stand for the copyright lines or authors named with each package.",
            ]
        out += ["", fenced(text.body)]

    out += [
        "",
        "## About this file",
        "",
        "Generated by tools/third_party_notices.py from src-tauri/Cargo.lock (targets %s, without"
        " development and build-only crates) and pnpm-lock.yaml (production packages). Run the script"
        " again after a dependency changes; `py -3 tools/third_party_notices.py --check-locks` checks"
        " the file against both lock files." % " and ".join(TARGETS),
        "",
        "Cargo.lock fingerprint: `%s`" % fingerprint,
        "",
    ]
    return "\n".join(out)


def local_path_leaks(text: str, paths: list[Path]) -> list[str]:
    """The local folders among `paths` that `text` names, in either slash direction."""
    lowered = text.lower()
    leaks = []
    for path in paths:
        for spelling in {str(path), path.as_posix()}:
            if len(spelling) > 3 and spelling.lower() in lowered:
                leaks.append(spelling)
    return sorted(set(leaks))


def cargo_home() -> Path:
    configured = os.environ.get("CARGO_HOME")
    return Path(configured) if configured else Path.home() / ".cargo"


def build() -> str:
    preference = accepted_licenses()
    rust = rust_packages(cargo_about_json(), preference)
    pnpm = find_program("pnpm")
    # On Windows pnpm is a .cmd file that runs through cmd.exe; the arguments are fixed words
    # without any character cmd.exe interprets.
    listing = run_json([pnpm, "licenses", "list", "--prod", "--json"], "is node_modules installed?")
    if not isinstance(listing, dict):
        raise NoticesError("pnpm licenses gave no object")
    production = pnpm_production(PNPM_LOCK.read_text(encoding="utf-8"))
    npm = npm_packages(listing, production, preference)
    text = render(rust, npm, cargo_lock_fingerprint(CARGO_LOCK.read_text(encoding="utf-8")))
    leaks = local_path_leaks(text, [ROOT, Path.home(), cargo_home()])
    if leaks:
        raise NoticesError("the notices would name local folders: %s" % ", ".join(leaks))
    return text


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="fail if the file differs from a fresh build")
    mode.add_argument("--check-locks", action="store_true", help="offline: fail if the file does not match the lock files")
    args = parser.parse_args(argv)
    try:
        if args.check_locks:
            problems = lock_problems(
                OUTPUT.read_text(encoding="utf-8"),
                CARGO_LOCK.read_text(encoding="utf-8"),
                PNPM_LOCK.read_text(encoding="utf-8"),
            )
            for problem in problems:
                print("THIRD_PARTY_NOTICES.md: %s" % problem, file=sys.stderr)
            if problems:
                print("Run: py -3 tools/third_party_notices.py", file=sys.stderr)
                return 1
            print("THIRD_PARTY_NOTICES.md matches the lock files.")
            return 0
        text = build()
        if args.check:
            current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.is_file() else ""
            if current != text:
                print("THIRD_PARTY_NOTICES.md is out of date. Run: py -3 tools/third_party_notices.py", file=sys.stderr)
                return 1
            print("THIRD_PARTY_NOTICES.md is up to date.")
            return 0
        OUTPUT.write_text(text, encoding="utf-8", newline="\n")
        print("Wrote %s (%d bytes)." % (OUTPUT.name, len(text.encode("utf-8"))))
        return 0
    except (NoticesError, OSError, ValueError) as error:
        print("third_party_notices: %s" % error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
