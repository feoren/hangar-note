"""Builds a Hangar Note release for Windows and publishes it, first on Forgejo, later on GitHub.

Usage:
  py -3 tools/release.py --version 0.1.0 --dry-run       # show what a release would do
  py -3 tools/release.py --version 0.1.0                 # date the changelog, set X.Y.Z+B, build
  py -3 tools/release.py --version 0.1.0 --allow-unsigned   # ... without Authenticode (warns)
  py -3 tools/release.py --publish forgejo --prerelease  # upload the built state to Forgejo
  py -3 tools/release.py --publish github --release 0.1.0   # later: the same files to GitHub
  py -3 tools/release.py --next 0.2.0                    # after the release: the upcoming version
  py -3 tools/release.py --push-main github              # a fix for a red CI run, without a release
  py -3 tools/release.py --linux 0.9.0                   # add the Linux bundles of the CI run (see below)
  py -3 tools/release.py --publish github --release 0.9.0 --complete   # ... and publish the draft
  py -3 tools/release.py --publish github --release 0.9.0 --complete --windows-only   # ... Windows only

The three steps are separate on purpose. --version builds and changes files in the repository,
--publish only uploads what <release folder>/<X.Y.Z-B>/ holds, and the script never commits: it
prints the files to commit after --version and --next.

Release folder: HANGAR_NOTE_RELEASE_DIR (environment, then the git-ignored .env in the repository
root) names the folder that holds one <X.Y.Z-B>/ folder per release. Every mode needs it, a dry run
too; there is no default. It must be an absolute path to a plain folder (no link or reparse point)
outside the repository; a missing folder is created by the first build if a folder above it exists.

Version scheme (docs/wiki/pages/decisions/0003-version-scheme.md): Major.Minor.Revision-Build.
The tag is vX.Y.Z-B; releases published before that keep their tag vX.Y.Z and are still found by
--release X.Y.Z. --version stops when the README images were rendered for another build number.
The build number B is `git rev-list --count HEAD` of the built state; Hangar Note has no base, so
a missing buildNumberBase in package.json counts as 0. Internally the files carry X.Y.Z+B (Tauri
turns it into the Windows file version X.Y.Z.B); shown and in file names it is X.Y.Z-B.

Rule "the code always carries the upcoming version": tauri.conf.json, package.json, Cargo.toml and
Cargo.lock name the version that ships next, and it is the highest entry of src/changelog.json,
still undated there. --version X.Y.Z must be that entry, must not be lower than the files and must
be higher than the last release (the highest dated changelog entry or a folder in the release
folder).
--next X.Y.Z moves the files to the following version and adds it to the changelog, empty and
undated; it is refused while the current top entry is not released.

--version X.Y.Z (Windows only):
  1. Checks the version rules, a clean working tree (untracked files included, git's fsmonitor,
     hooks and filters switched off) and build inputs Git does not see: Tauri config overrides
     next to tauri.conf.json, Cargo configs and rust-toolchain files in src-tauri, the repository
     and every folder above it, and an .npmrc in the repository. THIRD_PARTY_NOTICES.md, which the
     installer ships, must match src-tauri/Cargo.lock and pnpm-lock.yaml (the offline check of
     tools/third_party_notices.py --check-locks; ADR 0026).
  2. Dates the changelog entry and writes X.Y.Z+B into the four version files.
  3. Runs `tauri build --bundles nsis` (with CMake from PATH, the variable CMAKE or Visual
     Studio, for the dictation's whisper.cpp; libclang comes from LLVM; no GGML_*, WHISPER_*,
     CMAKE_* or RUSTFLAGS of the shell reaches it) and checks that the program imports no
     Visual C++ runtime DLL and carries every file of the frontend, which is built into a
     temporary folder beside the finished releases, away from sync clients. It runs through node.exe and the CLI's tauri.js directly, never
     through the pnpm.cmd shim, so no argument passes cmd.exe. No build process sees a variable
     named like a credential (ending in _TOKEN, _SECRET, _PASSWORD, _API_KEY and the like), a Tauri
     signing key variable or the HANGAR_NOTE_* signing settings; the
     Authenticode setting reaches Tauri as a --config file under src-tauri/target/ (git-ignored,
     never uploaded), removed afterwards.
  4. With Authenticode set up (see below), checks the signature of the installer and the program.
  5. Signs the installer for the updater (see "Updater signing" below) with
     `tauri signer sign --app-version X.Y.Z+B`, the only process that gets the key's path and
     password, and checks that the signature names the key the app trusts and that version. The
     copy in the release folder is then verified cryptographically, as installed copies do, by
     src-tauri/examples/verify_update_sig.rs (built before anything changes, with its hash
     checked before it runs); --publish verifies again before uploading.
  6. Puts the files to upload under <release folder>/<X.Y.Z-B>/:
       Hangar-Note_<X.Y.Z-B>_x64-setup.exe       the installer
       Hangar-Note_<X.Y.Z-B>_x64-setup.exe.sig   its updater signature
       SHA256SUMS.txt                            the installer's SHA-256 (sha256sum format, LF)
       latest.json                               the update feed: version X.Y.Z+B, the English
                                                 changelog items as notes, pub_date, and under
                                                 windows-x86_64 the signature and the installer's
                                                 GitHub download URL
     and BUILD_COMMIT, the id of the built commit, which is not uploaded.

--publish forgejo (the default target, always first):
  Needs the release commit: HEAD on main, clean, whose parent is BUILD_COMMIT and which changes
  nothing but the version files and the changelog. SHA256SUMS.txt must list exactly the installer,
  every file must be a regular file (no link or reparse point) inside the release folder, and each
  file is read once: the bytes whose SHA-256 was checked are the bytes uploaded. Then the script checks
  the installer's Authenticode signature and
  1. derives owner and repository from the fetch URL of the remote origin, whose host must be
     the host of the Forgejo URL (the project's own Forgejo instance),
  2. refuses when the Git config could send the push elsewhere (a remote named like a URL, an
     insteadOf or pushInsteadOf rule for the host) or when the repository's own config (its
     .git/config and every file included from there) sets core.sshCommand, core.askPass or
     credential.*,
  3. refuses when a tag or release of this X.Y.Z exists locally, on the server or as a release
     there, or when the token has no push permission for the repository,
  4. creates the tag vX.Y.Z-B, pushes main and the tag atomically to that fetch URL (never `git push
     origin`: origin also pushes to GitHub) and checks that git reports exactly that URL,
  5. creates the release through the Forgejo API as a draft, uploads the installer, its updater
     signature, SHA256SUMS.txt and latest.json (from 0.4.0 on, checked against each other, the
     public key and the changelog entry first; older folders have only the first and third),
     and only then publishes it (unless --draft). --prerelease marks it as such.
  FORGEJO_URL is the API root (environment, then the git-ignored .env in the repository root),
  else https://<host of origin>; https only. FORGEJO_TOKEN is the token (environment, then .env).
  .env is read as plain KEY=VALUE text, nothing in it runs. The token goes only into the
  Authorization header of the API requests; it is never printed, logged, written to a file or
  passed to a child process, and redirects are refused so it never reaches another host.

--publish github (later, after the owner's go):
  Uploads the same files of <release folder>/<X.Y.Z-B>/ without building again: checks them as above,
  needs the local tag from the Forgejo step (its parent must be BUILD_COMMIT), pushes that
  commit as main and the tag to the single push URL of the remote github, then runs
  `gh release create` as a draft with the files and publishes it with `gh release edit`. The
  release notes reach gh through standard input, never as a file in the release folder. The
  hashes are checked again right before and after gh reads the files. --release X.Y.Z names the
  release once --next has moved the files on.

--push-main forgejo, then --push-main github (after a release whose CI run failed):
  Pushes the clean HEAD of main, without a tag and without a release, so that a fix gets a CI run
  of its own. Same URL and Git config checks as --publish. It refuses when HEAD does not contain
  the newest release tag or main of the other side (never a force push), when that release is not
  published there yet, and for GitHub also while any workflow run on main is not finished.

Linux (docs/wiki/pages/decisions/0035-linux-release.md): the CI job linux-bundle builds the AppImage
and the .deb of a pushed commit, unsigned, as the workflow artifact "linux-bundles"; the updater key
never goes to CI. --version and the Forgejo step stay Windows only and unchanged, and so does a
GitHub release published in one go. The CI run exists only after the release commit reached GitHub
main, so a release with Linux takes four steps; the script starts no run and pushes only as before:
  1. py -3 tools/release.py --publish github --draft    pushes main and the tag as always and
     leaves a draft release with the Windows files; the push starts the CI run.
  2. Wait for the run (job linux-bundle) to finish, then
     py -3 tools/release.py --linux X.Y.Z               needs the tag of the Forgejo step. Downloads
     the artifact of the push run of ci.yml on main for the tagged commit (`gh run download`; only a
     finished, green run counts), or takes the files from --linux-bundles <folder>; each file name
     must carry this version. Signs the AppImage like the installer (same key, password and
     environment), verifies the copy like an installed app, and adds
       Hangar-Note_<X.Y.Z-B>_amd64.AppImage (+ .sig) and Hangar-Note_<X.Y.Z-B>_amd64.deb
     to release/<X.Y.Z-B>/, both to SHA256SUMS.txt, and the AppImage to latest.json under
     "linux-x86_64-appimage" next to windows-x86_64. The key carries the bundle type: the updater
     looks for "linux-x86_64-<type>" first, so a .deb is never offered the AppImage.
  3. py -3 tools/release.py --publish github --release X.Y.Z --complete
     checks every file again, uploads the Linux files, SHA256SUMS.txt and latest.json (replaced) to
     the draft, checks that the draft then holds exactly the checked files with their SHA-256
     (`digest` of gh, else the REST API) and only then publishes it; it pushes nothing and refuses
     a release that is not a draft. --linux takes --prerelease and --allow-unsigned (the latter:
     the installer must be signed otherwise) only to print this command with the same flags.
  If the Linux step cannot be finished (the CI run failed, the job is not green), the draft stays
  on GitHub, and a second `--publish github` would stop at the existing tag. The way out is
  py -3 tools/release.py --publish github --release X.Y.Z --complete --windows-only
     which uploads nothing and pushes nothing: it checks the tag, the draft and that the draft
     holds exactly the Windows files with their SHA-256, then publishes it. It refuses a folder
     that holds the Linux files already (latest.json names them then).
  Without a Linux step the draft is published like that too, or the release is made in one go
  without --draft, with Windows only.
  Every gh call names the repository with its host (github.com/OWNER/REPO), and the CI run's own
  head commit is compared with the release commit, not only gh's --commit filter.

Unsigned builds: --version and --publish refuse an installer without a valid, timestamped
Authenticode signature unless --allow-unsigned is given, which prints a warning and adds a line to
the release notes asking users to check the installer against SHA256SUMS.txt.

Authenticode code signing (optional through the environment):
  HANGAR_NOTE_CERT_THUMBPRINT   SHA-1 thumbprint of a certificate in the Windows certificate store;
                                Tauri then signs with signtool (SHA-256, timestamped).
  HANGAR_NOTE_TIMESTAMP_URL     timestamp server for it (default http://time.certum.pl).
  HANGAR_NOTE_TIMESTAMP_TSP     1 (default) = RFC 3161 (signtool /tr), 0 = legacy Authenticode (/t).
  HANGAR_NOTE_SIGN_COMMAND      instead, a signing command as a JSON argv with "%1" for the file.
  The setting goes to `tauri build` as a --config file; tauri.conf.json stays unchanged.

Updater signing (ADR 0014, required for --version):
  The key is %USERPROFILE%\\.hangar-note-release\\updater.key (the script never reads it; the signer
  gets its path as TAURI_SIGNING_PRIVATE_KEY_PATH), its password the generic credential
  "hangar-note-updater" in the Windows Credential Manager (read with CredReadW, handed only to the
  signer as TAURI_SIGNING_PRIVATE_KEY_PASSWORD, never printed or written). Missing key or password,
  or the password variable set in the shell, abort before anything changes. `tauri build` itself
  creates no updater artifacts and never sees the key: build scripts and dependencies run
  third-party code. The public key lives only in tauri.conf.json (plugins.updater.pubkey).
  Installed copies read latest.json from GitHub's latest release, so a pre-release is never
  offered as an update.

git, node, gh and PowerShell are taken only as absolute programs from PATH (on Windows only `.exe`),
never from the repository or the working folder. No dependencies beyond Python 3 and the project
toolchain. Never prints tokens, thumbprints or signing commands.
"""
import argparse
import base64
import collections
import ctypes
import datetime
import hashlib
import http.client
import json
import os
import re
import secrets
import shutil
import struct
import ssl
import stat
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import third_party_notices

ROOT = Path(__file__).resolve().parent.parent
TAURI_CONF = ROOT / "src-tauri" / "tauri.conf.json"
CARGO_TOML = ROOT / "src-tauri" / "Cargo.toml"
CARGO_LOCK = ROOT / "src-tauri" / "Cargo.lock"
PACKAGE_JSON = ROOT / "package.json"
CHANGELOG_JSON = ROOT / "src" / "changelog.json"
PNPM_LOCK = ROOT / "pnpm-lock.yaml"
# The files a release commit may change: the version in four places and the changelog date.
VERSION_FILES = frozenset(
    {
        "package.json",
        "src-tauri/tauri.conf.json",
        "src-tauri/Cargo.toml",
        "src-tauri/Cargo.lock",
        "src/changelog.json",
    }
)
CRATE_NAME = "hangar-note"
PRODUCT = "Hangar Note"
BUNDLE_DIR = ROOT / "src-tauri" / "target" / "release" / "bundle" / "nsis"
MAIN_EXE = ROOT / "src-tauri" / "target" / "release" / (CRATE_NAME + ".exe")
# Set by main() from HANGAR_NOTE_RELEASE_DIR (see release_dir()); None until then, so nothing can
# silently fall back to a folder in the repository.
RELEASE_DIR = None
RELEASE_DIR_VARIABLE = "HANGAR_NOTE_RELEASE_DIR"
# Where the temporary Authenticode --config file lives during `tauri build`: git-ignored, local to
# this machine and never uploaded (publishing reads only a version folder of the release folder,
# which may also be shared or synced), and not the system temp folder. Tauri writes its build
# output there anyway.
SIGNING_CONFIG_DIR = ROOT / "src-tauri" / "target"
CHECKSUMS_NAME = "SHA256SUMS.txt"
# The Tauri CLI's own entry point; run with node.exe, not through a .cmd shim.
TAURI_JS = ROOT / "node_modules" / "@tauri-apps" / "cli" / "tauri.js"
TAURI_CLI_PACKAGE = TAURI_JS.with_name("package.json")
BASE_VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
FULL_VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)(?:\+(\d+))?$")
DEFAULT_TIMESTAMP_URL = "http://time.certum.pl"
THUMBPRINT = re.compile(r"^[0-9A-F]{40}$")
TIMESTAMP_URL = re.compile(r"^https?://\S+$")
# Owner and repository names as Forgejo and GitHub allow them; also keeps them safe in URLs.
REPO_PART = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
ASSET_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
CHECKSUM_LINE = re.compile(r"^([0-9a-f]{64})  (.+)$")
API_TIMEOUT = 60
GITHUB_HOST = "github.com"
# Variables no child process needs except the one that uses them: the API token, gh's tokens and
# Tauri's updater key. Build scripts and dependencies run third-party code.
# Any variable whose name ends like a credential (the Forgejo token, gh's tokens, API keys and
# passwords of other tools the shell holds) counts as a secret.
SECRET_SUFFIXES = (
    "_TOKEN",
    "_SECRET",
    "_SECRET_KEY",
    "_PASSWORD",
    "_PASSWD",
    "_API_KEY",
    "_APIKEY",
    "_ACCESS_KEY",
    "_PRIVATE_KEY",
)
SECRET_PREFIX = "TAURI_SIGNING_PRIVATE_KEY"
# The Authenticode settings reach Tauri as a --config file; no child process needs the variables.
SIGNING_VARIABLES = frozenset(
    {
        "HANGAR_NOTE_CERT_THUMBPRINT",
        "HANGAR_NOTE_SIGN_COMMAND",
        "HANGAR_NOTE_TIMESTAMP_URL",
        "HANGAR_NOTE_TIMESTAMP_TSP",
    }
)
DOTENV = ROOT / ".env"
BUILD_COMMIT_NAME = "BUILD_COMMIT"
COMMIT_ID = re.compile(r"^[0-9a-f]{40}([0-9a-f]{24})?$")
# git variables a push over SSH may need; every other GIT_* variable could point git elsewhere.
GIT_SSH_VARIABLES = frozenset({"GIT_SSH", "GIT_SSH_COMMAND", "GIT_SSH_VARIANT", "GIT_ASKPASS"})


def fail(message):
    print("ERROR: " + message, file=sys.stderr)
    sys.exit(1)


def warn_unsigned(what):
    print()
    print("WARNING: %s is NOT code-signed (--allow-unsigned)." % what)
    print("  Windows SmartScreen warns on first start and users cannot see the publisher.")
    print("  The only integrity check users have is SHA256SUMS.txt.")
    print()


# ---------------------------------------------------------------------------------------------
# Authenticode


class SigningError(ValueError):
    """Invalid signing setting. The message never names the value, only the variable."""


def windows_signing_config(env):
    """The --config override for `tauri build` from the environment, or None when nothing is set.

    Pure function: it reads only the mapping it is given.
    """
    thumbprint = env.get("HANGAR_NOTE_CERT_THUMBPRINT", "").strip()
    command = env.get("HANGAR_NOTE_SIGN_COMMAND", "").strip()
    if thumbprint and command:
        raise SigningError(
            "HANGAR_NOTE_CERT_THUMBPRINT and HANGAR_NOTE_SIGN_COMMAND exclude each other; set only one."
        )
    if command:
        return {"bundle": {"windows": {"signCommand": _sign_command(command)}}}
    if not thumbprint:
        return None

    # Thumbprints copied from the certificate viewer often contain spaces, colons or an invisible
    # direction mark (U+200E) at the start; none of that is part of the value.
    thumbprint = re.sub(r"[\s:\u200e\u200f]", "", thumbprint).upper()
    if not THUMBPRINT.match(thumbprint):
        raise SigningError("HANGAR_NOTE_CERT_THUMBPRINT is not a SHA-1 thumbprint (40 hex characters).")

    # Without a timestamp the signature becomes invalid once the certificate expires.
    timestamp_url = env.get("HANGAR_NOTE_TIMESTAMP_URL", "").strip() or DEFAULT_TIMESTAMP_URL
    if not TIMESTAMP_URL.match(timestamp_url):
        raise SigningError(
            "HANGAR_NOTE_TIMESTAMP_URL must start with http:// or https:// and must not contain spaces."
        )
    tsp = env.get("HANGAR_NOTE_TIMESTAMP_TSP", "").strip() or "1"
    if tsp not in ("0", "1"):
        raise SigningError("HANGAR_NOTE_TIMESTAMP_TSP expects 0 or 1.")
    return {
        "bundle": {
            "windows": {
                "certificateThumbprint": thumbprint,
                "digestAlgorithm": "sha256",
                "timestampUrl": timestamp_url,
                # RFC 3161 (signtool /tr /td) yields SHA-256 timestamps; the legacy /t only SHA-1.
                "tsp": tsp == "1",
            }
        }
    }


def _sign_command(raw):
    """HANGAR_NOTE_SIGN_COMMAND as argv. Tauri's string form splits on spaces and breaks paths
    like "C:\\Program Files", so only a JSON array is accepted, passed on as {cmd, args}."""
    try:
        argv = json.loads(raw)
    except ValueError:
        raise SigningError(
            'HANGAR_NOTE_SIGN_COMMAND must be a JSON array, e.g. ["signtool.exe", "sign", ..., "%1"].'
        ) from None
    if not isinstance(argv, list) or len(argv) < 2 or not all(isinstance(part, str) and part for part in argv):
        raise SigningError("HANGAR_NOTE_SIGN_COMMAND must be a JSON array of at least two non-empty strings.")
    if not any("%1" in part for part in argv[1:]):
        raise SigningError('HANGAR_NOTE_SIGN_COMMAND needs an argument containing "%1" (the file).')
    return {"cmd": argv[0], "args": argv[1:]}


def unsigned_build_problem(signing, allow_unsigned):
    """Why --version must not build, or None. Unsigned only when the owner says so explicitly."""
    if signing is None and not allow_unsigned:
        return (
            "no Authenticode signing set up (HANGAR_NOTE_CERT_THUMBPRINT or HANGAR_NOTE_SIGN_COMMAND). "
            "Set one, or pass --allow-unsigned to build an unsigned installer on purpose."
        )
    return None


# Prints only the status, whether a timestamp is present and the signer's name. The path comes in
# through the environment so it never has to be spliced into PowerShell source and quoted.
VERIFY_SCRIPT = (
    "$s = Get-AuthenticodeSignature -LiteralPath $env:HANGAR_NOTE_VERIFY_PATH; "
    "[pscustomobject]@{ Status = [string]$s.Status; "
    "Timestamped = [bool]$s.TimeStamperCertificate; "
    "Signer = [string]$(if ($s.SignerCertificate) { $s.SignerCertificate.GetNameInfo('SimpleName', $false) }) } "
    "| ConvertTo-Json -Compress"
)


def signature_problem(report_text, signer=None):
    """Evaluates the JSON output of VERIFY_SCRIPT: None for a valid, timestamped signature (of
    `signer`, when one is named), otherwise the reason."""
    try:
        report = json.loads(report_text)
    except ValueError:
        return "output of Get-AuthenticodeSignature is not readable"
    if not isinstance(report, dict):
        return "output of Get-AuthenticodeSignature is not readable"
    status = report.get("Status")
    if status != "Valid":
        return "signature status %s instead of Valid" % (status if isinstance(status, str) else "unknown")
    if report.get("Timestamped") is not True:
        return "signature without timestamp (becomes invalid when the certificate expires)"
    if signer is not None and report.get("Signer") != signer:
        return "signed by %r instead of %r" % (report.get("Signer"), signer)
    return None


def authenticode_problem(path, signer=None):
    """None when `path` carries a valid, timestamped Authenticode signature (of `signer`, when one
    is named), otherwise why not."""
    if os.name != "nt":
        return "Authenticode can only be checked on Windows"
    shell = find_tool("pwsh", "powershell")
    if shell is None:
        return "neither pwsh nor powershell found on PATH to check the signature"
    env = without_secrets(os.environ)
    env["HANGAR_NOTE_VERIFY_PATH"] = str(path)
    result = subprocess.run(
        [shell, "-NoProfile", "-NonInteractive", "-Command", VERIFY_SCRIPT],
        env=env,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        return "Get-AuthenticodeSignature failed: %s" % result.stderr.strip()
    return signature_problem(result.stdout.strip(), signer)


# The WebView2 setup the installer carries (`webviewInstallMode: embedBootstrapper`). The Tauri
# bundler (tauri-cli 2.12.6, crates/tauri-bundler, `download_webview2_bootstrapper` and
# `tools_directory`) downloads it to <local app data>\tauri only when it is not there, and embeds
# whatever lies there without a check.
BOOTSTRAPPER_NAME = "MicrosoftEdgeWebview2Setup.exe"
BOOTSTRAPPER_SIGNER = "Microsoft Corporation"


def local_app_data():
    """The known folder the bundler's `dirs::cache_dir` asks Windows for, not the variable."""
    # FOLDERID_LocalAppData, {F1B32785-6FBA-4FCF-9D55-7B8E7F157091}
    folder_id = (ctypes.c_byte * 16).from_buffer_copy(
        bytes.fromhex("8527b3f1ba6fcf4f9d557b8e7f157091")
    )
    found = ctypes.c_wchar_p()
    result = ctypes.windll.shell32.SHGetKnownFolderPath(ctypes.byref(folder_id), 0, None, ctypes.byref(found))
    try:
        if result != 0 or not found.value:
            fail("the local app data folder cannot be determined")
        return Path(found.value)
    finally:
        ctypes.windll.ole32.CoTaskMemFree(found)


def webview2_bootstrapper(cache_dir=None):
    return (local_app_data() if cache_dir is None else cache_dir) / "tauri" / BOOTSTRAPPER_NAME


def bootstrapper_problem(path):
    """Why the setup the bundler just embedded must not ship, or None."""
    if not path.is_file():
        return "%s is missing, so what the installer carries is unknown" % path.name
    problem = authenticode_problem(path, signer=BOOTSTRAPPER_SIGNER)
    return None if problem is None else "%s: %s" % (path.name, problem)


def require_signature(path, allow_unsigned):
    """Aborts on an unsigned installer unless --allow-unsigned; returns whether it is signed."""
    problem = authenticode_problem(path)
    if problem is None:
        print("Signature valid, with timestamp: %s" % path.name)
        return True
    if not allow_unsigned:
        fail(
            "%s is not validly signed (%s). Sign it, or pass --allow-unsigned to publish it unsigned "
            "on purpose." % (path.name, problem)
        )
    warn_unsigned(path.name)
    return False


# ---------------------------------------------------------------------------------------------
# Programs and environments


def is_inside(path, folder):
    """Whether `path` is `folder` or lies below it (Windows: ignoring case)."""
    inner = os.path.normcase(os.path.abspath(path))
    outer = os.path.normcase(os.path.abspath(folder))
    try:
        return os.path.commonpath([inner, outer]) == outer
    except ValueError:
        # Different drives.
        return False


def find_program(name, search_path, excluded, windows, working_folder=None):
    """The first `name` in an absolute folder of `search_path` outside every `excluded` folder.

    Windows looks for programs in the working folder before PATH and prefers `.com` over `.exe`;
    a file planted in the repository could then run instead of git or node. So only `<name>.exe`
    counts there (a .cmd or .bat would also run through cmd.exe), relative PATH entries are
    skipped, folders inside `excluded` (the repository) never count, also not through a link, and
    neither does `working_folder` itself.
    """
    program = name + ".exe" if windows else name
    excluded = [Path(folder).resolve() for folder in excluded]
    working = os.path.normcase(str(Path(working_folder).resolve())) if working_folder else None
    for entry in search_path.split(os.pathsep):
        entry = entry.strip().strip('"')
        if not entry or not os.path.isabs(entry):
            continue
        try:
            folder = Path(entry).resolve(strict=True)
        except OSError:
            continue
        candidate = folder / program
        if not candidate.is_file() or (not windows and not os.access(candidate, os.X_OK)):
            continue
        real = candidate.resolve()
        if any(is_inside(path, other) for path in (folder, real) for other in excluded):
            continue
        if working in (os.path.normcase(str(folder)), os.path.normcase(str(real.parent))):
            continue
        return str(candidate)
    return None


def find_tool(*names):
    """Absolute path of the first of `names` on PATH, or None."""
    try:
        working_folder = Path.cwd()
    except OSError:
        working_folder = None
    for name in names:
        found = find_program(name, os.environ.get("PATH", ""), [ROOT], os.name == "nt", working_folder)
        if found:
            return found
    return None


def resolve_tool(*names):
    """Absolute path of the first of `names` on PATH; aborts when none is there."""
    found = find_tool(*names)
    if found is None:
        fail(
            "%s not found on PATH (programs in the repository or the working folder are never used)"
            % " or ".join(names)
        )
    return found


def is_secret_variable(name):
    upper = name.upper()
    return upper.endswith(SECRET_SUFFIXES) or upper.startswith(SECRET_PREFIX) or upper in SIGNING_VARIABLES


def without_secrets(environ, keep=()):
    """A copy of `environ` without tokens, Tauri's updater key variables and the signing settings
    (Windows names ignore case); `keep` names variables that stay (gh needs its own token)."""
    kept = {name.upper() for name in keep}
    return {
        name: value for name, value in environ.items() if name.upper() in kept or not is_secret_variable(name)
    }


def git_environment(environ, allow_ssh=False):
    """The environment of every git call: no secrets and no GIT_* variable, through which GIT_DIR,
    GIT_INDEX_FILE or GIT_CONFIG_* would point git at another repository or config. A push or
    ls-remote (`allow_ssh`) keeps the variables that choose the SSH program."""
    return {
        name: value
        for name, value in without_secrets(environ).items()
        if not name.upper().startswith("GIT_") or (allow_ssh and name.upper() in GIT_SSH_VARIABLES)
    }


def git_run(*args, allowed=(0,), network=False):
    """Runs git in ROOT and returns the finished process; aborts on an exit code outside `allowed`.

    `core.fsmonitor=false` and a hooks path below a regular file (git itself, where no folder can
    exist) switch off the programs a repository's config can make git run on its own; the command
    line wins over every config file. `tag.gpgSign=false` keeps `git tag` from starting a signer.
    """
    program = resolve_tool("git")
    command = [
        program,
        "--no-pager",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=" + program,
        "-c",
        "tag.gpgSign=false",
        *args,
    ]
    result = subprocess.run(
        command,
        cwd=ROOT,
        env=git_environment(os.environ, allow_ssh=network),
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode not in allowed:
        fail("git %s failed: %s" % (args[0], result.stderr.strip()))
    return result


def git(*args):
    return git_run(*args).stdout.strip()


# Settings through which a repository makes git run a program on a file (clean, smudge, process).
FILTER_KEYS = r"^filter\..*\.(clean|smudge|process)$"


def filter_overrides(config_output):
    """`-c` arguments that switch off every filter driver `git config -z --get-regexp` listed.
    None when a driver name cannot be passed back through `-c`, which splits at the first `=`."""
    names = set()
    for record in config_output.split("\0"):
        key = record.split("\n", 1)[0]
        if not key:
            continue
        name = key[len("filter.") :].rpartition(".")[0] if key.startswith("filter.") else ""
        if not name or "=" in name:
            return None
        names.add(name)
    overrides = []
    for name in sorted(names):
        for setting in ("clean=", "smudge=", "process=", "required=false"):
            overrides += ["-c", "filter.%s.%s" % (name, setting)]
    return overrides


def working_tree_dirty():
    """Whether `git status` reports any change, untracked files included, without running a
    program the repository names (filters are read first and switched off)."""
    config = git_run("config", "-z", "--get-regexp", FILTER_KEYS, allowed=(0, 1))
    overrides = filter_overrides(config.stdout if config.returncode == 0 else "")
    if overrides is None:
        fail("the repository configures a filter whose name git cannot switch off; check .git/config")
    status = git_run(
        *overrides,
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--ignore-submodules=all",
        "--untracked-files=all",
    )
    return bool(status.stdout.strip())


# ---------------------------------------------------------------------------------------------
# Build inputs Git does not see

# Tauri merges these into tauri.conf.json (platform files, TOML and JSON5 forms).
TAURI_CONFIG_OVERRIDE = re.compile(r"^tauri(\.[^.]+)?\.(conf\.json5?|toml)$", re.IGNORECASE)
# Read by Cargo and rustup in the build folder and every folder above it.
CARGO_INPUTS = (
    Path(".cargo") / "config",
    Path(".cargo") / "config.toml",
    Path("rust-toolchain"),
    Path("rust-toolchain.toml"),
)


def build_input_problems(root, ancestors=None):
    """Files that change the build although `git status` may not show them: Tauri config
    overrides next to tauri.conf.json, Cargo configs and toolchain files in src-tauri, the
    repository and every folder above it (`ancestors`, default all up to the drive root) and an
    .npmrc in the repository."""
    root = Path(root)
    tauri_dir = root / "src-tauri"
    found = []
    if tauri_dir.is_dir():
        found += sorted(
            path
            for path in tauri_dir.iterdir()
            if TAURI_CONFIG_OVERRIDE.match(path.name) and path.name != "tauri.conf.json"
        )
    if ancestors is None:
        ancestors = list(root.resolve().parents)
    for folder in [tauri_dir, root, *ancestors]:
        for name in CARGO_INPUTS:
            # lexists: a dangling link or a folder in its place counts as well.
            if os.path.lexists(folder / name):
                found.append(folder / name)
    if os.path.lexists(root / ".npmrc"):
        found.append(root / ".npmrc")
    return found


def tracked_build_inputs(paths):
    """The `paths` Git tracks in this repository; a tracked file shows up in `git status`."""
    inside = {}
    for path in paths:
        try:
            inside[Path(path).resolve().relative_to(ROOT).as_posix()] = path
        except ValueError:
            continue
    if not inside:
        return set()
    listed = git_run("ls-files", "-z", "--", *inside).stdout
    return {inside[name] for name in listed.split("\0") if name in inside}


def check_build_inputs():
    found = build_input_problems(ROOT)
    known = tracked_build_inputs(found)
    found = [path for path in found if path not in known]
    if found:
        fail(
            "these files would change the build but Git does not check them; move them away or "
            "release from a fresh clone:\n  %s" % "\n  ".join(str(path) for path in found)
        )


def notices_problem(root):
    """Why THIRD_PARTY_NOTICES.md under `root` would ship out of date, or None (ADR 0026). The
    offline check: it needs no cargo-about, so a release depends on nothing new; building the file
    again stays a separate step."""
    try:
        problems = third_party_notices.lock_problems(
            (root / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8"),
            (root / "src-tauri" / "Cargo.lock").read_text(encoding="utf-8"),
            (root / "pnpm-lock.yaml").read_text(encoding="utf-8"),
        )
    except (third_party_notices.NoticesError, OSError, ValueError) as error:
        problems = [str(error)]
    if not problems:
        return None
    return "THIRD_PARTY_NOTICES.md does not match the lock files (run py -3 tools/third_party_notices.py):\n  %s" % (
        "\n  ".join(problems)
    )


# ---------------------------------------------------------------------------------------------
# Version files and changelog


def read_json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def write_json(path, data):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        json.dump(data, f, ensure_ascii=False, indent=2)
        f.write("\n")


def current_version():
    return read_json(TAURI_CONF)["version"]


def replace_json_version(text, version):
    """`text` with the top-level "version" replaced, or None. Only the value changes: json.dump
    would reformat the file and `pnpm format:check` would then fail."""
    updated, count = re.subn(r'(?m)^(  "version":\s*")[^"]*(")', r"\g<1>" + version + r"\g<2>", text, count=1)
    if count != 1 or json.loads(updated).get("version") != version:
        return None
    return updated


def replace_cargo_version(text, version):
    """Cargo.toml with the version of the [package] section replaced (not a dependency's), or None."""
    updated, count = re.subn(
        r'(\[package\][^\[]*?\nversion\s*=\s*")[^"]+(")', r"\g<1>" + version + r"\g<2>", text, count=1
    )
    return updated if count == 1 else None


def replace_lock_version(text, version):
    """Cargo.lock with the version of this crate's package entry replaced, or None."""
    updated, count = re.subn(
        r'(\[\[package\]\]\r?\nname = "%s"\r?\nversion = ")[^"]+(")' % re.escape(CRATE_NAME),
        r"\g<1>" + version + r"\g<2>",
        text,
        count=1,
    )
    return updated if count == 1 else None


def set_version(version):
    """Writes `version` into the four version files; checks all of them before writing any."""
    edits = []
    for path, replace in (
        (TAURI_CONF, replace_json_version),
        (PACKAGE_JSON, replace_json_version),
        (CARGO_TOML, replace_cargo_version),
        (CARGO_LOCK, replace_lock_version),
    ):
        updated = replace(path.read_text(encoding="utf-8"), version)
        if updated is None:
            fail("version not found in %s" % path.relative_to(ROOT).as_posix())
        edits.append((path, updated))
    for path, updated in edits:
        path.write_text(updated, encoding="utf-8", newline="\n")


def read_changelog():
    try:
        entries = read_json(CHANGELOG_JSON)
    except (OSError, ValueError) as error:
        fail("changelog %s is not readable: %s" % (CHANGELOG_JSON, error))
    if not isinstance(entries, list):
        fail("changelog %s is not a list" % CHANGELOG_JSON)
    return entries


def find_entry(entries, version):
    for entry in entries:
        if isinstance(entry, dict) and entry.get("version") == version:
            return entry
    return None


def changelog_notes(entry):
    """The English items of `entry` as a Markdown list; None when it has none. English because the
    release pages belong to the public repository."""
    items = entry.get("items") if isinstance(entry, dict) else None
    lines = []
    for item in items if isinstance(items, list) else []:
        text = item.get("en") if isinstance(item, dict) else None
        if isinstance(text, str) and text.strip():
            lines.append("- " + text.strip())
    return "\n".join(lines) if lines else None


UNSIGNED_NOTE = (
    "This build is not code-signed yet. Check the installer against SHA256SUMS.txt before you "
    "run it, for example with `Get-FileHash` or `sha256sum -c SHA256SUMS.txt --ignore-missing`."
)


def release_notes(entry, signed):
    """The text of the release page: the changelog items, plus a warning when unsigned."""
    notes = changelog_notes(entry)
    if notes is None:
        fail("changelog entry %s has no English items" % entry.get("version"))
    if not signed:
        notes += "\n\n" + UNSIGNED_NOTE
    return notes


def build_number_from(package, commit_count):
    """buildNumberBase from package.json plus the commit count (ADR 0003). Hangar Note has no
    base, so a missing field counts as 0."""
    base = package.get("buildNumberBase", 0)
    if not isinstance(base, int) or isinstance(base, bool) or base < 0:
        fail("buildNumberBase in package.json must be a whole number >= 0.")
    return base + commit_count


def commit_count(revision="HEAD"):
    return int(git("rev-list", "--count", revision))


def build_number():
    return build_number_from(read_json(PACKAGE_JSON), commit_count())


def parse_version(version):
    """((X, Y, Z), build number or None); None if the text does not fit the scheme."""
    match = FULL_VERSION.match(version) if isinstance(version, str) else None
    if not match:
        return None
    build = match.group(4)
    return tuple(int(part) for part in match.group(1, 2, 3)), (int(build) if build is not None else None)


def dotted(version_tuple):
    return ".".join(map(str, version_tuple))


def display(internal):
    """0.1.0+14 -> 0.1.0-14 (shown and in file names; '+' breaks download URLs)."""
    return internal.replace("+", "-")


def tag_name(version):
    """0.1.0+14 -> v0.1.0-14, the tag of a release (ADR 0003: shown versions carry the build)."""
    return "v%s" % display(version)


def legacy_tag_name(base_version):
    """0.1.0 -> v0.1.0, the tag of releases published before the tag carried the build number.
    Those tags stay as they are, so their releases are still found by it."""
    return "v%s" % base_version


def is_version_tag(tag, base_version):
    return re.match(r"^v%s(-\d+)?$" % re.escape(base_version), tag) is not None


def version_tags(base_version):
    """Every local tag of X.Y.Z, in either form."""
    name = legacy_tag_name(base_version)
    listed = git("tag", "--list", name, name + "-*").splitlines()
    return sorted(tag for tag in listed if is_version_tag(tag, base_version))


def release_tag(version):
    """The tag of the built release X.Y.Z+B: the old form when that is how it was published,
    otherwise the one with the build number, whether it exists yet or not."""
    tag = tag_name(version)
    legacy = legacy_tag_name(dotted(parse_version(version)[0]))
    if local_tag_commit(tag) is None and local_tag_commit(legacy) is not None:
        return legacy
    return tag


# The README images name the version they were rendered with in a PNG text chunk, written by
# tools/readme-shots (stampVersion in png.mjs).
IMAGE_VERSION_KEY = b"hangar-note-version"
README_IMAGES = ROOT / "docs" / "images"
# How the screenshot tool names every image it writes into docs/images.
RENDERED_IMAGE_PREFIX = "hangar-note-"


def image_version(data):
    """The version a README image was rendered with, or None without the text chunk."""
    offset = 8
    while offset + 8 <= len(data):
        length, kind = struct.unpack_from(">I4s", data, offset)
        if kind == b"tEXt":
            key, _, value = data[offset + 8 : offset + 8 + length].partition(b"\0")
            if key == IMAGE_VERSION_KEY:
                return value.decode("ascii", "replace")
        offset += 12 + length
    return None


def readme_image_problem(images, version):
    """Why the README images do not show the build `version` (X.Y.Z+B), or None. Every image of
    the screenshot tool must carry that version: one without the text chunk is left over from an
    older release. Other pictures may lie beside them; at least one image must carry the version."""
    wanted = display(version)
    found = {path.name: image_version(path.read_bytes()) for path in sorted(Path(images).glob("*.png"))}
    other = [
        "%s (%s)" % (name, shown or "no version")
        for name, shown in found.items()
        if shown != wanted and (shown is not None or name.startswith(RENDERED_IMAGE_PREFIX))
    ]
    if wanted in found.values() and not other:
        return None
    detail = "others show: %s" % ", ".join(other) if other else "none carries a version"
    return (
        "the README images must show %s; %s. Run `pnpm readme:shots`, delete images it no longer "
        "writes and commit them as the last commit before the build (after more commits: "
        "`pnpm readme:shots --build <number>`)" % (wanted, detail)
    )


def installer_name(version):
    return "Hangar-Note_%s_x64-setup.exe" % display(version)


def release_title(version):
    return "%s %s" % (PRODUCT, display(version))


def changelog_versions(entries):
    """(version as a tuple, date or None) for every readable entry."""
    found = []
    for entry in entries if isinstance(entries, list) else []:
        version = entry.get("version") if isinstance(entry, dict) else None
        if isinstance(version, str) and BASE_VERSION.match(version):
            found.append((tuple(int(part) for part in version.split(".")), entry.get("date")))
    return found


def release_folders(release_dir):
    """{folder name: (X, Y, Z)} for every X.Y.Z-B or X.Y.Z folder in the release folder."""
    found = {}
    if release_dir.is_dir():
        for child in release_dir.iterdir():
            parsed = parse_version(child.name.replace("-", "+", 1)) if child.is_dir() else None
            if parsed is not None:
                found[child.name] = parsed[0]
    return found


def last_published(entries, release_dir):
    """Highest released version: a dated changelog entry or a folder in the release folder (the
    changelog date only arrives with the release commit)."""
    found = [version for version, date in changelog_versions(entries) if date is not None]
    found += list(release_folders(release_dir).values())
    return max(found) if found else None


def release_problem(version, file_version, entries, release_dir):
    """Why --version X.Y.Z is not allowed, or None (rule "the code always carries the upcoming
    version", ADR 0003)."""
    if not BASE_VERSION.match(version):
        return "--version expects X.Y.Z, e.g. 0.1.0 (the script adds the build number)"
    new = tuple(int(part) for part in version.split("."))
    existing = sorted(name for name, found in release_folders(release_dir).items() if found == new)
    if existing:
        return "%s exists already; delete it to build %s again." % (Path(release_dir) / existing[0], version)
    versions = changelog_versions(entries)
    if not versions:
        return "src/changelog.json has no entry; add the upcoming version there."
    highest = max(version_tuple for version_tuple, _ in versions)
    if new != highest:
        return "--version %s must be the highest version in src/changelog.json (%s)." % (version, dotted(highest))
    parsed = parse_version(file_version)
    if parsed is None:
        return "version '%s' in tauri.conf.json does not match the scheme X.Y.Z or X.Y.Z+Build" % file_version
    if new < parsed[0]:
        return "--version %s is lower than the version in the files (%s)." % (version, dotted(parsed[0]))
    published = last_published(entries, release_dir)
    if published is not None and new <= published:
        return "%s must be higher than the released %s." % (version, dotted(published))
    return None


def next_problem(version, file_version, entries, release_dir):
    """Why --next X.Y.Z is not allowed, or None. The highest version so far must be released
    (dated), and the new one must be higher than everything before it."""
    if not BASE_VERSION.match(version):
        return "--next expects X.Y.Z, e.g. 0.2.0"
    new = tuple(int(part) for part in version.split("."))
    versions = changelog_versions(entries)
    if versions:
        highest, date = max(versions, key=lambda pair: pair[0])
        if date is None:
            return "%s is not released yet (changelog entry without date); release it first." % dotted(highest)
        if new <= highest:
            return "--next %s must be higher than %s in the changelog." % (version, dotted(highest))
    parsed = parse_version(file_version)
    if parsed is not None and new <= parsed[0]:
        return "--next %s must be higher than the version in the files (%s)." % (version, file_version)
    published = last_published(entries, release_dir)
    if published is not None and new <= published:
        return "--next %s must be higher than the released %s." % (version, dotted(published))
    return None


def with_next_entry(entries, version):
    """Changelog with an empty, undated entry for the upcoming version at the top."""
    return [{"version": version, "date": None, "items": []}, *entries]


def suggest_next(version):
    """Suggestion after a release: the next minor version, 0.1.0 -> 0.2.0."""
    major, minor, _ = (int(part) for part in version.split("."))
    return "%d.%d.0" % (major, minor + 1)


def release_commit_problem(head_count, build, changed_files):
    """Why HEAD is not the release commit of build `build`, or None.

    The build ran on a clean tree at `build` commits; the release commit adds exactly one commit
    that changes only the version files and the changelog. So the tag names the built source.
    """
    if head_count != build + 1:
        return (
            "HEAD has %d commits; the release commit of build %d must be commit %d (exactly one "
            "commit with the version files after the built state)" % (head_count, build, build + 1)
        )
    extra = sorted(set(changed_files) - VERSION_FILES)
    if extra:
        return "the release commit changes more than the version files: %s" % ", ".join(extra)
    return None


def print_commit_hint(files, message):
    print("Commit these files now (the script never commits):")
    print("  git add %s" % " ".join(sorted(files)))
    print('  git commit -m "%s"' % message)


def prepare_next(version, dry_run):
    """--next: the files to the upcoming version (without build number), plus the changelog entry."""
    entries = read_changelog()
    problem = next_problem(version, current_version(), entries, RELEASE_DIR)
    if problem:
        fail(problem)
    if dry_run:
        print("Dry run: would set the version files to %s and add it empty to src/changelog.json." % version)
        return
    set_version(version)
    write_json(CHANGELOG_JSON, with_next_entry(entries, version))
    print("Upcoming version %s set and added empty to src/changelog.json." % version)
    print_commit_hint(VERSION_FILES, "chore(release): start %s" % version)


# ---------------------------------------------------------------------------------------------
# Release folder


class ReleaseDirError(ValueError):
    pass


def release_dir(environ, dotenv, root):
    """The release folder: HANGAR_NOTE_RELEASE_DIR from the environment first, then from .env.

    A setting rather than a folder in the repository, because the releases are kept outside the
    repository and that path must not appear in this public file. There is no fallback: a release
    that silently landed in the repository could be committed or synced by accident. The folder
    must be absolute, outside `root`, and a plain folder (no link or reparse point that could point
    the upload elsewhere). A missing folder is fine when the closest existing path above it is a
    folder; collect() creates it. Raises ReleaseDirError with the reason.
    """
    value = (environ.get(RELEASE_DIR_VARIABLE) or "").strip() or (dotenv.get(RELEASE_DIR_VARIABLE) or "").strip()
    if not value:
        raise ReleaseDirError(
            "%s is not set; set it in the environment or in .env in the repository root to an absolute "
            "folder outside the repository (see the top of tools/release.py)" % RELEASE_DIR_VARIABLE
        )
    if not Path(value).is_absolute():
        raise ReleaseDirError("%s must be an absolute path, not %r" % (RELEASE_DIR_VARIABLE, value))
    folder = Path(os.path.abspath(value))
    root = Path(root)
    # Both as written and with links resolved, so a junction above it cannot lead back inside.
    if is_inside(folder, root) or is_inside(folder.resolve(), root.resolve()):
        raise ReleaseDirError("%s must lie outside the repository: %s" % (RELEASE_DIR_VARIABLE, folder))
    try:
        problem = plain_stat_problem(os.lstat(folder), directory=True)
    except FileNotFoundError:
        above = next((parent for parent in folder.parents if os.path.lexists(parent)), None)
        if above is None or not above.is_dir():
            raise ReleaseDirError("%s %s cannot be created" % (RELEASE_DIR_VARIABLE, folder)) from None
        return folder
    except OSError as error:
        raise ReleaseDirError("%s %s is not usable: %s" % (RELEASE_DIR_VARIABLE, folder, error.strerror)) from None
    if problem:
        raise ReleaseDirError("%s %s %s" % (RELEASE_DIR_VARIABLE, folder, problem))
    return folder


# ---------------------------------------------------------------------------------------------
# Checksums


def sha256_hex(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def checksums_text(target, names):
    """Lines in the format of `sha256sum` (two spaces, text mode), so `sha256sum -c` accepts them."""
    return "".join("%s  %s\n" % (sha256_hex(target / name), name) for name in names)


def write_checksums(target, names):
    # Bytes instead of text mode: on Windows, text mode would write CRLF, which sha256sum -c rejects.
    (target / CHECKSUMS_NAME).write_bytes(checksums_text(target, names).encode("utf-8"))


# st_file_attributes bit of a symbolic link, junction or other reparse point (Windows).
FILE_ATTRIBUTE_REPARSE_POINT = 0x400


def plain_stat_problem(st, directory=False):
    """Why a stat result (from os.lstat) is no plain file or folder, or None. Links and Windows
    reparse points could point the upload at a file outside the release folder."""
    if getattr(st, "st_file_attributes", 0) & FILE_ATTRIBUTE_REPARSE_POINT:
        return "is a link or reparse point"
    if directory and not stat.S_ISDIR(st.st_mode):
        return "is not a folder"
    if not directory and not stat.S_ISREG(st.st_mode):
        return "is not a regular file"
    return None


def read_plain_file(path):
    """The bytes of `path`, read once; raises ValueError when it is missing, a link, a reparse
    point or was swapped between the check and the read."""
    try:
        before = os.lstat(path)
    except FileNotFoundError:
        raise ValueError("is missing") from None
    problem = plain_stat_problem(before)
    if problem:
        raise ValueError(problem)
    with open(path, "rb") as handle:
        if not os.path.samestat(before, os.fstat(handle.fileno())):
            raise ValueError("changed while it was opened")
        return handle.read()


def release_folder_problem(target, release_root):
    """Why `target` is no plain folder inside `release_root`, or None."""
    try:
        problem = plain_stat_problem(os.lstat(target), directory=True)
    except FileNotFoundError:
        return "%s is missing" % target
    if problem:
        return "%s %s" % (target, problem)
    if not is_inside(Path(target).resolve(), Path(release_root).resolve()):
        return "%s is not inside %s" % (target, release_root)
    return None


Asset = collections.namedtuple("Asset", "name data sha256")


def read_release_files(target, installer, release_root, extras=()):
    """([installer, SHA256SUMS.txt, *extras] as Assets, problems). SHA256SUMS.txt must list exactly
    the installer and, from the Linux step on (ADR 0035), the `extras` (the AppImage and the .deb)
    in that order; each file is read once, so the bytes whose hash was checked are the bytes that
    are uploaded."""
    problem = release_folder_problem(target, release_root)
    if problem:
        return [], [problem]
    try:
        sums = read_plain_file(Path(target) / CHECKSUMS_NAME)
        text = sums.decode("utf-8")
    except (ValueError, OSError, UnicodeDecodeError) as error:
        return [], ["%s %s" % (CHECKSUMS_NAME, error)]
    listed, problems = [], []
    for line in text.split("\n"):
        if not line:
            continue
        match = CHECKSUM_LINE.match(line)
        if not match or not ASSET_NAME.match(match.group(2)):
            problems.append("%s has an unreadable line: %r" % (CHECKSUMS_NAME, line[:120]))
            continue
        listed.append(match.groups())
    names = [installer, *extras]
    if [name for _, name in listed] != names:
        problems.append("%s must list exactly %s" % (CHECKSUMS_NAME, ", ".join(names)))
    if problems:
        return [], problems
    assets = []
    for expected, name in listed:
        try:
            data = read_plain_file(Path(target) / name)
        except (ValueError, OSError) as error:
            return [], ["%s %s" % (name, error)]
        digest = hashlib.sha256(data).hexdigest()
        if digest != expected:
            return [], ["%s does not match its SHA-256 in %s" % (name, CHECKSUMS_NAME)]
        assets.append(Asset(name, data, digest))
    sums_asset = Asset(CHECKSUMS_NAME, sums, hashlib.sha256(sums).hexdigest())
    return [assets[0], sums_asset, *assets[1:]], []


def read_build_commit(target):
    """The commit id <release folder>/<X.Y.Z-B>/BUILD_COMMIT names, or None."""
    try:
        text = read_plain_file(Path(target) / BUILD_COMMIT_NAME).decode("ascii").strip()
    except (ValueError, OSError, UnicodeDecodeError):
        return None
    return text if COMMIT_ID.match(text) else None


# ---------------------------------------------------------------------------------------------
# Updater (ADR 0014)

# The updater key lives in the release machine's user profile, never in the repository or a synced
# folder; its password in the Windows Credential Manager as a generic credential.
UPDATER_KEY_FOLDER = ".hangar-note-release"
UPDATER_KEY_NAME = "updater.key"
CREDENTIAL_TARGET = "hangar-note-updater"
# What `tauri signer sign` reads; the signer takes a path only through the _PATH variable
# (TAURI_SIGNING_PRIVATE_KEY must hold the key itself, checked with Tauri CLI 2.12.6).
KEY_PATH_VARIABLE = "TAURI_SIGNING_PRIVATE_KEY_PATH"
KEY_PASSWORD_VARIABLE = "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"
LATEST_NAME = "latest.json"
SIGNATURE_SUFFIX = ".sig"
# The updater looks up `{os}-{arch}-{bundle}` first, then `{os}-{arch}` (tauri-plugin-updater 2.14).
UPDATER_PLATFORM = "windows-x86_64"
# The Linux AppImage's entry: tauri-plugin-updater 2.14.1 looks for `linux-x86_64-<bundle type>`
# first and then `linux-x86_64`; the plain key would offer the AppImage to .deb installations too,
# which cannot install it (ADR 0035).
LINUX_PLATFORM = "linux-x86_64-appimage"
# The first version installed copies update from; older release folders have no updater files.
FIRST_UPDATER_VERSION = (0, 4, 0)
CRED_TYPE_GENERIC = 1
# Node reads these before it runs the CLI (`--require`, extra module folders); the signer, the only
# process that sees the key's password, runs without them.
NODE_SETTINGS = ("NODE_OPTIONS", "NODE_PATH", "NODE_EXTRA_CA_CERTS", "NODE_REPL_EXTERNAL_MODULE")


def updater_key_path(environ):
    """%USERPROFILE%\\.hangar-note-release\\updater.key, or None without a user profile."""
    profile = environ.get("USERPROFILE", "").strip()
    return Path(profile) / UPDATER_KEY_FOLDER / UPDATER_KEY_NAME if profile else None


def updater_key_problem(path):
    """Why the updater key cannot be used, or None. Only looked at, never read: the signer reads it."""
    if path is None:
        return "USERPROFILE is not set, so the updater key %s\\%s cannot be found" % (UPDATER_KEY_FOLDER, UPDATER_KEY_NAME)
    try:
        problem = plain_stat_problem(os.lstat(path))
    except FileNotFoundError:
        return "the updater key %s is missing" % path
    except OSError as error:
        return "the updater key %s is not readable: %s" % (path, error.strerror)
    if problem:
        return "the updater key %s %s" % (path, problem)
    return None


class CREDENTIALW(ctypes.Structure):
    """CREDENTIALW of wincred.h; plain ctypes types, so the module also imports off Windows."""

    _fields_ = [
        ("Flags", ctypes.c_uint32),
        ("Type", ctypes.c_uint32),
        ("TargetName", ctypes.c_wchar_p),
        ("Comment", ctypes.c_wchar_p),
        ("LastWritten", ctypes.c_uint64),
        ("CredentialBlobSize", ctypes.c_uint32),
        ("CredentialBlob", ctypes.POINTER(ctypes.c_ubyte)),
        ("Persist", ctypes.c_uint32),
        ("AttributeCount", ctypes.c_uint32),
        ("Attributes", ctypes.c_void_p),
        ("TargetAlias", ctypes.c_wchar_p),
        ("UserName", ctypes.c_wchar_p),
    ]


def credential_api():
    """advapi32's CredReadW and CredFree with their signatures, or None off Windows."""
    if os.name != "nt":
        return None
    advapi = ctypes.WinDLL("advapi32", use_last_error=True)
    advapi.CredReadW.argtypes = [
        ctypes.c_wchar_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.POINTER(ctypes.POINTER(CREDENTIALW)),
    ]
    advapi.CredReadW.restype = ctypes.c_int
    advapi.CredFree.argtypes = [ctypes.c_void_p]
    advapi.CredFree.restype = None
    return advapi


def decode_credential_blob(blob):
    """The password of a generic credential. cmdkey, the Credential Manager and keyring store it as
    UTF-16LE; a trailing NUL some tools add is not part of it. None when it is no such text."""
    if len(blob) % 2:
        return None
    try:
        text = blob.decode("utf-16-le")
    except UnicodeDecodeError:
        return None
    text = text.rstrip("\0")
    return text if text and "\0" not in text else None


def read_generic_credential(target, api=None):
    """The secret of the generic credential `target` from the Windows Credential Manager, or None
    when there is none (or this is not Windows). The value is never printed or written anywhere."""
    api = credential_api() if api is None else api
    if api is None:
        return None
    pointer = ctypes.POINTER(CREDENTIALW)()
    if not api.CredReadW(target, CRED_TYPE_GENERIC, 0, ctypes.byref(pointer)):
        return None
    try:
        credential = pointer.contents
        size = credential.CredentialBlobSize
        blob = ctypes.string_at(credential.CredentialBlob, size) if size and credential.CredentialBlob else b""
        return decode_credential_blob(blob)
    finally:
        api.CredFree(pointer)


UpdaterSigning = collections.namedtuple("UpdaterSigning", "key_path password")


def password_variable_problem(environ):
    """Why the key's password must not come from `environ`, or None: every program started from
    that shell could read it. Names only the variable, never its value."""
    if any(name.upper() == KEY_PASSWORD_VARIABLE for name in environ):
        return (
            "%s is set in the environment; remove it (PowerShell: Remove-Item Env:%s). The script takes "
            "the password from the Windows Credential Manager (%s) only." % (KEY_PASSWORD_VARIABLE, KEY_PASSWORD_VARIABLE, CREDENTIAL_TARGET)
        )
    return None


def updater_signing(environ, read_credential=read_generic_credential):
    """The updater key's path and password, or abort before anything is built or published."""
    problem = password_variable_problem(environ)
    if problem:
        fail(problem)
    key_path = updater_key_path(environ)
    problem = updater_key_problem(key_path)
    if problem:
        fail("%s. Updates must be signed (ADR 0014); nothing was changed." % problem)
    password = read_credential(CREDENTIAL_TARGET)
    if not password:
        fail(
            "no password for the updater key: store it in the Windows Credential Manager as a generic "
            "credential named %s (cmdkey /generic:%s /user:release /pass), then run again. Nothing was "
            "changed." % (CREDENTIAL_TARGET, CREDENTIAL_TARGET)
        )
    return UpdaterSigning(key_path, password)


def signer_environment(environ, signing):
    """The signer's environment: no tokens, no other signing settings, no Node settings that could
    load code into it, and the key's path and password, which no other process gets."""
    env = {
        name: value
        for name, value in without_secrets(environ).items()
        if name.upper() not in NODE_SETTINGS and not name.upper().startswith("NPM_CONFIG_")
    }
    env[KEY_PATH_VARIABLE] = str(signing.key_path)
    env[KEY_PASSWORD_VARIABLE] = signing.password
    return env


def minisign_lines(encoded):
    """The lines of a Tauri updater signature or public key: base64 of minisign's text form."""
    try:
        return base64.b64decode(encoded.strip(), validate=True).decode("utf-8").splitlines()
    except (ValueError, UnicodeDecodeError):
        return None


def minisign_key_id(encoded):
    """The 8-byte key id of a signature or public key as hex, as minisign prints it (little-endian),
    or None when the text has another shape."""
    lines = minisign_lines(encoded)
    try:
        blob = base64.b64decode(lines[1].strip(), validate=True)
    except (TypeError, IndexError, ValueError):
        return None
    if len(blob) < 10:
        return None
    return blob[2:10][::-1].hex().upper()


def signed_version(signature_text):
    """The `version:` field of a signature's trusted comment (`tauri signer sign --app-version`)."""
    for line in minisign_lines(signature_text) or []:
        if line.startswith("trusted comment: "):
            for field in line[len("trusted comment: ") :].split("\t"):
                if field.startswith("version:"):
                    return field[len("version:") :]
    return None


def updater_pubkey():
    """The public key installed copies check updates against (tauri.conf.json, plugins.updater)."""
    try:
        return read_json(TAURI_CONF)["plugins"]["updater"]["pubkey"]
    except (KeyError, TypeError):
        fail("tauri.conf.json has no plugins.updater.pubkey")


def update_signature_problem(signature_text, pubkey, version):
    """Why installed copies would refuse this signature, or None: it must come from the key whose
    public half the app ships and carry the version latest.json announces (`requireSignedVersion`).
    The cryptographic check itself is the plugin's, on every installed copy."""
    signed = minisign_key_id(signature_text)
    if signed is None:
        return "the updater signature cannot be read"
    shipped = minisign_key_id(pubkey)
    if shipped is None:
        return "the updater public key in tauri.conf.json cannot be read"
    if signed != shipped:
        return "the installer was signed with key %s, but the app trusts only key %s" % (signed, shipped)
    if signed_version(signature_text) != version:
        return "the updater signature is not bound to version %s" % version
    return None


def sign_update(signing, setup, version, expected_sha256):
    """Signs the finished installer for the updater with `tauri signer sign --app-version` and
    returns the signature text. Runs after the build (and after Authenticode, which changes the
    file); the installer must keep the hash taken before."""
    if sha256_hex(setup) != expected_sha256:
        fail("%s changed after it was checked; nothing was signed" % setup.name)
    signature = setup.with_name(setup.name + SIGNATURE_SUFFIX)
    # Only a signature written by this run counts.
    signature.unlink(missing_ok=True)
    env = signer_environment(os.environ, signing)
    command = tauri_command("signer", "sign", "--app-version", version, str(setup))
    result = subprocess.run(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL, check=False)
    del env
    if result.returncode != 0:
        fail("tauri signer sign failed (exit code %d); check the key and its password" % result.returncode)
    try:
        text = read_plain_file(signature).decode("ascii").strip()
    except (ValueError, OSError, UnicodeDecodeError) as error:
        fail("updater signature %s %s" % (signature.name, error))
    if sha256_hex(setup) != expected_sha256:
        fail("%s changed while it was signed for the updater" % setup.name)
    problem = update_signature_problem(text, updater_pubkey(), version)
    if problem:
        fail(problem)
    return text


VERIFIER_NAME = "verify_update_sig"
# The signature verifier built before `tauri build`, and its SHA-256 at that point.
Verifier = collections.namedtuple("Verifier", "path sha256")


def verifier_from_messages(output):
    """The example's executable from `cargo build --message-format=json` output, or None. The path
    comes from Cargo's own report, so CARGO_TARGET_DIR or a profile setting cannot send the check
    to another file."""
    for line in (output or "").splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        target = message.get("target") if isinstance(message, dict) else None
        if (
            message.get("reason") == "compiler-artifact"
            and isinstance(target, dict)
            and target.get("name") == VERIFIER_NAME
            and "example" in (target.get("kind") or [])
            and isinstance(message.get("executable"), str)
        ):
            return Path(message["executable"])
    return None


def build_verifier():
    """Builds src-tauri/examples/verify_update_sig.rs (minisign-verify, the crate and call of
    tauri-plugin-updater) and returns it with its hash. Built before anything is signed or
    uploaded, so no build script runs between the check and its use; never with the key."""
    command = [
        resolve_tool("cargo"),
        "build",
        "--locked",
        "--offline",
        "--message-format=json",
        "--manifest-path",
        str(CARGO_TOML),
        "--example",
        VERIFIER_NAME,
    ]
    result = subprocess.run(
        command,
        cwd=ROOT,
        env=without_secrets(os.environ),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode != 0:
        fail("building the signature verifier failed (exit code %d)" % result.returncode)
    executable = verifier_from_messages(result.stdout)
    if executable is None or not executable.is_file():
        fail("cargo built no %s example" % VERIFIER_NAME)
    return Verifier(executable, sha256_hex(executable))


def verification_problem(verifier, installer, signature, version):
    """Checks the signature the way installed copies do: minisign's signature over the installer
    and the global signature over the trusted comment, which must carry `version:<version>`.
    The key id check only compares labels; this proves the signature. None when it holds."""
    if not verifier.path.is_file() or sha256_hex(verifier.path) != verifier.sha256:
        return "the signature verifier changed after it was built; nothing was verified"
    command = [str(verifier.path), str(installer), str(signature), updater_pubkey(), version]
    result = subprocess.run(
        command, cwd=ROOT, env=without_secrets(os.environ), stdin=subprocess.DEVNULL, check=False
    )
    if result.returncode != 0:
        return "the updater signature failed the verification installed copies run (reason above)"
    return None


def github_repository():
    """owner/repository of the single push URL of the remote github (the update feed's home)."""
    urls = [line for line in git("remote", "get-url", "--push", "--all", "github").splitlines() if line.strip()]
    if len(urls) != 1:
        fail("the remote github must have exactly one push URL, found: %d" % len(urls))
    try:
        remote = parse_remote_url(urls[0])
    except ValueError as error:
        fail("github: %s" % error)
    if remote.host != GITHUB_HOST:
        fail("the push URL of the remote github does not point at %s" % GITHUB_HOST)
    return urls[0], "%s/%s" % (remote.owner, remote.repo)


def download_url(repo, tag, installer):
    """Where the installer of a release lies on GitHub; latest.json names it for the updater."""
    return "https://%s/%s/releases/download/%s/%s" % (GITHUB_HOST, repo, tag, installer)


def utc_timestamp(moment):
    """RFC 3339 in UTC, as the updater parses `pub_date`."""
    return moment.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def latest_json(version, notes, pub_date, signature, url):
    """The update feed (Tauri's static format): one platform, the installer and its signature."""
    return {
        "version": version,
        "notes": notes,
        "pub_date": pub_date,
        "platforms": {UPDATER_PLATFORM: {"signature": signature, "url": url}},
    }


def latest_json_bytes(feed):
    return (json.dumps(feed, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


PUB_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$")


def latest_json_problem(data, version, signature, url, notes, linux=None):
    """Why latest.json does not announce exactly this build, or None. Every field counts: the notes
    reach every installed copy's update dialog, so they must be the changelog's English items, and
    no field the script does not write may ride along. `linux` is (signature, url) of the AppImage
    once the Linux step ran (ADR 0035): then the feed names exactly the two platforms, Windows
    first; without it exactly Windows."""
    try:
        feed = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        return "%s is not JSON" % LATEST_NAME
    if not isinstance(feed, dict) or feed.get("version") != version:
        return "%s does not announce %s" % (LATEST_NAME, version)
    if set(feed) != {"version", "notes", "pub_date", "platforms"}:
        return "%s has other fields than version, notes, pub_date and platforms" % LATEST_NAME
    if feed.get("notes") != notes:
        return "%s carries other notes than the changelog entry" % LATEST_NAME
    if not isinstance(feed.get("pub_date"), str) or not PUB_DATE.fullmatch(feed["pub_date"]):
        return "%s has no pub_date in the form YYYY-MM-DDTHH:MM:SSZ" % LATEST_NAME
    expected = [(UPDATER_PLATFORM, signature, url)]
    if linux is not None:
        expected.append((LINUX_PLATFORM, linux[0], linux[1]))
    platforms = feed.get("platforms")
    if not isinstance(platforms, dict) or list(platforms) != [name for name, _, _ in expected]:
        return "%s must name exactly the platform %s" % (LATEST_NAME, ", ".join(name for name, _, _ in expected))
    for name, expected_signature, expected_url in expected:
        entry = platforms[name]
        if not isinstance(entry, dict) or set(entry) != {"signature", "url"} or entry.get("url") != expected_url:
            return "%s names another download than %s" % (LATEST_NAME, expected_url)
        if not expected_url.startswith("https://"):
            return "%s must name an https download" % LATEST_NAME
        if entry.get("signature") != expected_signature:
            return "%s carries another signature than the .sig beside it" % LATEST_NAME
    return None


def needs_updater_files(base_version):
    """Whether a release must carry latest.json and the signature (every one since the updater)."""
    return tuple(int(part) for part in base_version.split(".")) >= FIRST_UPDATER_VERSION


def read_updater_files(target, installer, version, url, pubkey, notes, linux=None):
    """([signature, latest.json] as Assets, problems), plus the AppImage's signature as a third
    Asset when `linux` is (AppImage name, its download URL): each read once, the signatures from
    the key the app trusts and bound to `version`, latest.json announcing exactly this build with
    `notes`."""
    sig_name = installer + SIGNATURE_SUFFIX
    names = [sig_name, LATEST_NAME]
    linux_sig_name = None
    if linux is not None:
        linux_sig_name = linux[0] + SIGNATURE_SUFFIX
        names.append(linux_sig_name)
    read = {}
    for name in names:
        try:
            read[name] = read_plain_file(Path(target) / name)
        except (ValueError, OSError) as error:
            return [], ["%s %s" % (name, error)]
    sig_data, feed_data = read[sig_name], read[LATEST_NAME]
    try:
        signature = sig_data.decode("ascii").strip()
        linux_signature = read[linux_sig_name].decode("ascii").strip() if linux_sig_name else None
    except UnicodeDecodeError:
        return [], ["%s is not a signature" % sig_name]
    problems = []
    for text in (signature, linux_signature):
        if text is None:
            continue
        problem = update_signature_problem(text, pubkey, version)
        if problem:
            problems.append(problem)
    problem = latest_json_problem(
        feed_data, version, signature, url, notes, None if linux is None else (linux_signature, linux[1])
    )
    if problem:
        problems.append(problem)
    if problems:
        return [], problems
    assets = [
        Asset(sig_name, sig_data, hashlib.sha256(sig_data).hexdigest()),
        Asset(LATEST_NAME, feed_data, hashlib.sha256(feed_data).hexdigest()),
    ]
    if linux_sig_name:
        data = read[linux_sig_name]
        assets.append(Asset(linux_sig_name, data, hashlib.sha256(data).hexdigest()))
    return assets, []


# ---------------------------------------------------------------------------------------------
# Linux (ADR 0035)

# The CI job linux-bundle (ubuntu-22.04) builds the AppImage and the .deb, unsigned, as the workflow
# artifact "linux-bundles" of the push run of .github/workflows/ci.yml; the updater key never goes
# to CI. This script never starts a run and never pushes for it: the run exists once the release
# commit was pushed to GitHub (`--publish github`), and `--linux` only fetches its result.
LINUX_ARTIFACT = "linux-bundles"
CI_WORKFLOW = "ci.yml"
# What Tauri's bundler names the files (productName, version, arch); renamed like the installer.
LINUX_BUNDLE = re.compile(r"^(?:Hangar[ -]Note|hangar-note)_(.+)_amd64\.(AppImage|deb)$")
# Where --linux puts the downloaded artifact, inside release/<X.Y.Z-B>/; removed afterwards.
LINUX_DOWNLOAD_NAME = "linux-download"


def linux_bundle_names(version):
    """Names under release/: the shown version, like the installer (0.9.0+231 -> 0.9.0-231)."""
    shown = display(version)
    return "Hangar-Note_%s_amd64.AppImage" % shown, "Hangar-Note_%s_amd64.deb" % shown


def linux_names_in(target, version):
    """(AppImage name, .deb name) when the release folder has the Linux files, None when it has
    neither (a Windows-only release). One without the other is a broken folder."""
    names = linux_bundle_names(version)
    present = [(Path(target) / name).exists() for name in names]
    if not any(present):
        return None
    if not all(present):
        fail("%s has only one of %s; remove it or run --linux again" % (target, " and ".join(names)))
    return names


# The bundles found for this release, and their SHA-256 at that moment: both must hold until the
# copies under release/ are made.
LinuxBundles = collections.namedtuple("LinuxBundles", "appimage deb deb_sha256 appimage_sha256")


def find_linux_bundles(folder, version):
    """The AppImage and the .deb in `folder` (any depth: the artifact keeps the appimage/ and deb/
    folders), or None when there is neither. Aborts unless there is exactly one of each and both
    names carry `version`: a bundle of another commit would announce a build that is not this one.
    Links are skipped, the folder may come from a download."""
    folder = Path(folder)
    found = {".AppImage": [], ".deb": []}
    if folder.is_dir():
        for path in sorted(folder.rglob("*")):
            if path.suffix in found and path.is_file() and not path.is_symlink():
                found[path.suffix].append(path)
    if not any(found.values()):
        return None
    for suffix, paths in found.items():
        if len(paths) != 1:
            fail("expected exactly one %s in %s, found: %d" % (suffix, folder, len(paths)))
        match = LINUX_BUNDLE.match(paths[0].name)
        if not match or match.group(1) not in (version, display(version)):
            fail("%s is not a bundle of version %s; take the CI run of the release commit" % (paths[0].name, version))
    appimage, deb = found[".AppImage"][0], found[".deb"][0]
    return LinuxBundles(appimage, deb, sha256_hex(deb), sha256_hex(appimage))


def pick_ci_run(runs_text, commit):
    """(run id, None) for the newest finished, successful push run of ci.yml on main for `commit` in
    `gh run list --json` output, or (None, reason). Only push runs on main: a pull request run
    builds code that is not on main, and only a finished, green run has a trustworthy artifact.
    The run's own headSha is compared, not only gh's --commit filter."""
    try:
        runs = json.loads(runs_text)
    except ValueError:
        return None, "the output of gh run list is not readable"
    if not isinstance(runs, list):
        return None, "the output of gh run list is not readable"
    pushed = [
        run
        for run in runs
        if isinstance(run, dict)
        and run.get("event") == "push"
        and run.get("headBranch") == "main"
        and run.get("headSha") == commit
    ]
    if not pushed:
        return None, "no CI run of %s on main yet; publish on GitHub first (--publish github --draft)" % commit[:12]
    run = pushed[0]
    run_id = run.get("databaseId")
    if not isinstance(run_id, int) or isinstance(run_id, bool):
        return None, "the output of gh run list is not readable"
    if run.get("status") != "completed":
        return None, "CI run %d of %s has not finished yet; wait for the job linux-bundle" % (run_id, commit[:12])
    conclusion = run.get("conclusion")
    if conclusion != "success":
        return None, "CI run %d of %s did not succeed (conclusion: %s); fix it and release again" % (
            run_id,
            commit[:12],
            conclusion if isinstance(conclusion, str) and conclusion else "none",
        )
    return run_id, None


def gh_repo(repo):
    """HOST/OWNER/REPO for gh's --repo: with the host named, a GH_HOST in the environment cannot
    send the call to another server."""
    return "%s/%s" % (GITHUB_HOST, repo)


def download_linux_bundles(commit, folder):
    """Downloads the artifact linux-bundles of the CI run of `commit` into a fresh `folder`."""
    _, repo = github_repository()
    repo = gh_repo(repo)
    gh = resolve_tool("gh")
    listed = gh_run(
        [
            gh, "run", "list",
            "--repo", repo,
            "--workflow", CI_WORKFLOW,
            "--commit", commit,
            "--json", "databaseId,status,conclusion,event,headBranch,headSha",
            "--limit", "20",
        ]
    ).stdout
    run_id, problem = pick_ci_run(listed, commit)
    if problem:
        fail(problem)
    shutil.rmtree(folder, ignore_errors=True)
    Path(folder).mkdir(parents=True)
    print("Downloading %s of CI run %d ..." % (LINUX_ARTIFACT, run_id))
    # The artifact exists only when its job got to its last step, and for 14 days.
    gh_run([gh, "run", "download", str(run_id), "--repo", repo, "--name", LINUX_ARTIFACT, "--dir", str(folder)])


def attestation_argv(gh, appimage, repo, commit):
    """The argv of `gh attestation verify` for a bundle (AppImage or .deb) the CI job attested:
    made by this repository's ci.yml (the signer workflow), on refs/heads/main, from the release
    commit, and not on a self-hosted runner. An argv list, never a shell text."""
    return [
        gh, "attestation", "verify", str(appimage),
        "--repo", repo,
        "--signer-workflow", "%s/.github/workflows/%s" % (repo, CI_WORKFLOW),
        "--source-ref", "refs/heads/main",
        "--source-digest", commit,
        "--deny-self-hosted-runners",
    ]


def verify_linux_attestation(appimage, commit):
    """Checks the build provenance of a downloaded bundle (AppImage or .deb) before it is used: the updater key
    must never sign a file that did not come out of this repository's CI on main (ADR 0035). The
    verification reads only; it needs `gh` to be logged in."""
    _, repo = github_repository()
    gh = resolve_tool("gh")
    gh_run(attestation_argv(gh, appimage, repo, commit))


def read_release_manifest(target, version, repo):
    """latest.json of the Windows run for `version`, with its installer's name. --linux only adds
    to a finished release, and the Windows entry must already name the installer's GitHub download
    URL of `repo` (owner/repository of the remote github): an edited feed does not decide where the
    Linux entry points."""
    path = Path(target) / LATEST_NAME
    try:
        manifest = read_json(path)
        url = manifest["platforms"][UPDATER_PLATFORM]["url"]
    except (OSError, ValueError, KeyError, TypeError):
        fail("%s is missing or has no %s entry; run --version first" % (path, UPDATER_PLATFORM))
    if manifest.get("version") != version or not isinstance(url, str) or "/" not in url:
        fail("%s does not belong to version %s; run --version first" % (path, version))
    setup_name = url.rsplit("/", 1)[1]
    parsed = parse_version(version)
    # Either tag form: publishing compares the URL with the tag that really exists.
    tags = [] if parsed is None else [tag_name(version), legacy_tag_name(dotted(parsed[0]))]
    if url not in [download_url(repo, tag, setup_name) for tag in tags]:
        fail("%s names another download than the one of %s on %s" % (LATEST_NAME, version, GITHUB_HOST))
    if not (Path(target) / setup_name).is_file():
        fail("%s is missing; run --version first" % (Path(target) / setup_name))
    return manifest, setup_name


def collect_linux(bundles, signature, version, target, verifier, repo):
    """Copies both bundles under release/ with the AppImage's signature, verifies the copy the way
    installed copies do, and lists both in SHA256SUMS.txt and the AppImage in latest.json. The
    copies must have the hashes that held through signing. Returns the installer's name and the
    Linux names."""
    manifest, setup_name = read_release_manifest(target, version, repo)
    appimage_name, deb_name = linux_bundle_names(version)
    copies = [
        (bundles.appimage, target / appimage_name, bundles.appimage_sha256),
        (bundles.deb, target / deb_name, bundles.deb_sha256),
    ]
    sig_copy = target / (appimage_name + SIGNATURE_SUFFIX)

    def discard(message):
        for _, copy, _ in copies:
            copy.unlink(missing_ok=True)
        sig_copy.unlink(missing_ok=True)
        fail(message)

    for source, copy, expected in copies:
        if sha256_hex(source) != expected:
            fail("%s changed after it was found; nothing was collected" % source.name)
    for source, copy, _ in copies:
        shutil.copy2(source, copy)
    if any(sha256_hex(copy) != expected for _, copy, expected in copies):
        discard("a Linux bundle changed after it was signed or found; nothing was collected")
    sig_copy.write_bytes(signature.encode("ascii"))
    problem = verification_problem(verifier, target / appimage_name, sig_copy, version)
    if problem:
        discard(problem)
    write_checksums(target, [setup_name, appimage_name, deb_name])
    manifest["platforms"][LINUX_PLATFORM] = {
        "signature": signature,
        # Beside the installer: the same release, so the same tag.
        "url": manifest["platforms"][UPDATER_PLATFORM]["url"].rsplit("/", 1)[0] + "/" + appimage_name,
    }
    (target / LATEST_NAME).write_bytes(latest_json_bytes(manifest))
    return setup_name, [appimage_name, deb_name]


def add_linux(base_version, bundles_dir, dry_run, prerelease=False, allow_unsigned=False):
    """--linux X.Y.Z: adds the signed AppImage and the .deb of the CI run of the release commit to
    the built release. Needs the tag from the Forgejo step (it names the release commit that was
    pushed to GitHub, whose CI run built the bundles), and works before or after --next.
    `prerelease` and `allow_unsigned` only shape the follow-up command it prints, which must carry
    the flags of the publication; an unsigned installer is refused without --allow-unsigned."""
    rel = resolve_release(base_version)
    tag = release_tag(rel.full)
    commit = local_tag_commit(tag)
    if commit is None:
        fail("tag %s is missing; publish on Forgejo first (--publish forgejo)" % tag)
    problem = build_commit_problem(rel, git("rev-parse", commit + "^1"))
    if problem:
        fail(problem)
    _, repo = github_repository()
    read_release_manifest(rel.target, rel.full, repo)
    # The key and its password before anything is downloaded, as --version does.
    updater = updater_signing(os.environ)
    updater_pubkey()
    downloaded = bundles_dir is None
    folder = rel.target / LINUX_DOWNLOAD_NAME if downloaded else Path(bundles_dir)
    appimage_name, deb_name = linux_bundle_names(rel.full)
    if dry_run:
        print("Dry run, nothing changed. --linux %s would:" % rel.base)
        if downloaded:
            print("  download the artifact %s of the CI run of %s (workflow %s)" % (LINUX_ARTIFACT, commit[:12], CI_WORKFLOW))
        else:
            print("  take the bundles from %s" % folder)
        print("  verify the build provenance of the AppImage and the .deb (gh attestation verify, signer workflow %s, ref refs/heads/main)" % CI_WORKFLOW)
        print("  sign the AppImage: tauri signer sign --app-version %s (key and password found)" % rel.full)
        print("  write %s, its %s, %s, list both in %s and name the AppImage as %s in %s" % (
            appimage_name, SIGNATURE_SUFFIX, deb_name, CHECKSUMS_NAME, LINUX_PLATFORM, LATEST_NAME))
        return
    signed = require_signature(rel.target / installer_name(rel.full), allow_unsigned)
    # The verifier is built (and its hash taken) before anything is downloaded, so no build script
    # runs between finding the bundles and signing them.
    verifier = build_verifier()
    if downloaded:
        download_linux_bundles(commit, folder)
    bundles = find_linux_bundles(folder, rel.full)
    if bundles is None:
        fail("no Linux bundles in %s; the release stays without Linux" % folder)
    # Only a file the CI job of this repository built on main from the release commit is signed.
    verify_linux_attestation(bundles.appimage, commit)
    verify_linux_attestation(bundles.deb, commit)
    # The hash taken when the AppImage was found is the one that must hold through signing and
    # copying.
    signature = sign_update(updater, bundles.appimage, rel.full, bundles.appimage_sha256)
    del updater
    setup_name, linux_names = collect_linux(bundles, signature, rel.full, rel.target, verifier, repo)
    problem = verification_problem(verifier, rel.target / setup_name, rel.target / (setup_name + SIGNATURE_SUFFIX), rel.full)
    if problem:
        fail(problem)
    if downloaded:
        shutil.rmtree(folder, ignore_errors=True)
    print()
    print("Linux added to %s: %s (updater: %s) and %s." % (rel.target, linux_names[0], LINUX_PLATFORM, linux_names[1]))
    print("Then complete the draft release on GitHub (all files are checked again first):")
    print("  " + github_publish_hint(rel.base, signed, prerelease) + " --complete")
    print("or, to publish the draft with Windows only (nothing is uploaded, nothing is pushed):")
    print("  " + github_publish_hint(rel.base, signed, prerelease) + " --complete --windows-only")


# ---------------------------------------------------------------------------------------------
# Building


def locked_cli_version(lock_text):
    """The @tauri-apps/cli version the root importer of pnpm-lock.yaml pins, or None."""
    match = re.search(
        r"(?m)^      '@tauri-apps/cli':\r?\n        specifier: [^\n]*\n        version: ([^\s(]+)", lock_text
    )
    return match.group(1) if match else None


def cli_version_problem(package_text, lock_text):
    """None when the installed CLI has the version the lock file pins, otherwise the reason."""
    locked = locked_cli_version(lock_text)
    if locked is None:
        return "pnpm-lock.yaml names no version of @tauri-apps/cli"
    try:
        installed = json.loads(package_text).get("version")
    except (ValueError, AttributeError):
        installed = None
    if installed != locked:
        return "node_modules has @tauri-apps/cli %s, but pnpm-lock.yaml pins %s; run pnpm install --frozen-lockfile" % (
            installed,
            locked,
        )
    return None


def tauri_command(*args):
    """argv for the Tauri CLI: node.exe with the CLI's tauri.js, then `args`.

    pnpm and npx are .cmd files on Windows; CreateProcess runs those through cmd.exe, which
    interprets `&`, `%` and quotes in every argument (BatBadBut). node.exe takes the argv as is.
    """
    node = resolve_tool("node")
    if not TAURI_JS.is_file():
        fail("Tauri CLI missing: %s (run pnpm install)" % TAURI_JS)
    try:
        problem = cli_version_problem(
            TAURI_CLI_PACKAGE.read_text(encoding="utf-8"), PNPM_LOCK.read_text(encoding="utf-8")
        )
    except OSError as error:
        problem = "Tauri CLI or pnpm-lock.yaml not readable: %s (run pnpm install)" % error
    if problem:
        fail(problem)
    return [node, str(TAURI_JS), *args]


# Where Visual Studio (and its Build Tools) keep the CMake they ship, below the Program Files folders.
VS_CMAKE = "Microsoft Visual Studio/*/*/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe"


def find_cmake(environ, program_folders=None):
    """The CMake the local dictation's whisper.cpp is built with (ADR 0049): the one CMAKE names,
    else the one on PATH, else the newest one Visual Studio ships; None without any."""
    named = environ.get("CMAKE")
    if named:
        return named if Path(named).is_file() else None
    found = find_tool("cmake")
    if found is not None:
        return found
    if program_folders is None:
        program_folders = [environ.get(name) for name in ("ProgramFiles", "ProgramFiles(x86)")]
    shipped = [path for folder in program_folders if folder for path in Path(folder).glob(VS_CMAKE)]
    return str(max(shipped)) if shipped else None


def find_libclang(environ):
    """The folder of libclang.dll, which bindgen needs for whisper.cpp: the one LIBCLANG_PATH
    names, else LLVM below the Program Files folders, else beside clang on PATH; None without."""
    named = environ.get("LIBCLANG_PATH")
    if named:
        return named if (Path(named) / "libclang.dll").is_file() else None
    for name in ("ProgramFiles", "ProgramFiles(x86)"):
        folder = environ.get(name)
        if folder and (Path(folder) / "LLVM" / "bin" / "libclang.dll").is_file():
            return str(Path(folder) / "LLVM" / "bin")
    clang = find_tool("clang")
    if clang is not None and (Path(clang).parent / "libclang.dll").is_file():
        return str(Path(clang).parent)
    return None


# What would change how whisper.cpp or the program is built if the shell had it set: the cmake
# and whisper-rs-sys crates read these, RUSTFLAGS (also per target) replaces the flags of
# .cargo/config.toml, and the compiler reads CL, _CL_ and the C and C++ flags.
BUILD_OVERRIDES = ("GGML_", "WHISPER_", "CMAKE_")
BUILD_OVERRIDE_NAMES = re.compile(
    r"(CARGO_(ENCODED_|BUILD_|TARGET_\w+_)?)?RUSTFLAGS|_?CL_?|((HOST|TARGET)_)?C(XX)?FLAGS(_\w+)?"
)


def build_environment(environ, cmake, libclang=None):
    """The build's environment: without secrets and build overrides, with CMake and libclang,
    when found, named for the crates that need them."""
    env = {
        name: value
        for name, value in without_secrets(environ).items()
        if not name.upper().startswith(BUILD_OVERRIDES) and not BUILD_OVERRIDE_NAMES.fullmatch(name.upper())
    }
    if cmake is not None:
        env["CMAKE"] = cmake
    if libclang is not None:
        env["LIBCLANG_PATH"] = libclang
    return env


def imported_dlls(path):
    """The DLLs the Windows program at `path` names in its import and delay import tables."""
    data = Path(path).read_bytes()
    try:
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[:2] != b"MZ" or data[pe : pe + 4] != b"PE\0\0":
            raise ValueError("%s is no Windows program" % path)
        sections, optional_size = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
        optional = pe + 24
        directories = optional + {0x20B: 112, 0x10B: 96}[struct.unpack_from("<H", data, optional)[0]]
        table = [struct.unpack_from("<III", data, optional + optional_size + 40 * index + 12) for index in range(sections)]

        def offset(rva):
            for address, size, raw in table:
                if address <= rva < address + size:
                    return raw + rva - address
            raise ValueError("%s: an import points outside its sections" % path)

        names = []
        # (directory, size of one descriptor, where its DLL name's address is)
        for index, size, at in ((1, 20, 12), (13, 32, 4)):
            start = struct.unpack_from("<I", data, directories + 8 * index)[0]
            if not start:
                continue
            entry = offset(start)
            while True:
                name = struct.unpack_from("<I", data, entry + at)[0]
                if not name:
                    break
                first = offset(name)
                names.append(data[first : data.index(b"\0", first)].decode("ascii"))
                entry += size
        return names
    except (struct.error, KeyError, IndexError) as error:
        raise ValueError("%s is no readable Windows program" % path) from error


def runtime_problem(program):
    """Why the built program needs the Visual C++ runtime, which a fresh Windows does not have,
    or None. It is linked in (.cargo/config.toml, crt-static)."""
    try:
        needed = [name for name in imported_dlls(program) if name.lower().startswith(("msvcp140", "vcruntime140"))]
    except (OSError, ValueError) as error:
        return str(error)
    if needed:
        return "%s needs the Visual C++ runtime (%s); it must be linked statically" % (program, ", ".join(needed))
    return None


# Tells vite.config.ts where to write the frontend.
FRONTEND_VARIABLE = "HANGAR_NOTE_FRONTEND_DIR"
# What Vite names its files; a sync client's conflict copy ("index (conflict ...).html") does not fit.
FRONTEND_FILE = re.compile(r"[A-Za-z0-9_./-]+")


def new_frontend_folder(release_root):
    """A new empty folder for the frontend of one build. It lies beside the finished releases,
    not in the repository: a sync client may watch that, and one renamed dist/index.html and
    dist/assets between Vite and Cargo, so 0.12.0 shipped without its user interface."""
    release_root.mkdir(parents=True, exist_ok=True)
    folder = release_root / (".frontend-%s" % secrets.token_hex(8))
    folder.mkdir()
    return folder


def frontend_problem(folder, program):
    """Why `program` does not carry the whole frontend built into `folder`, or None. Tauri embeds
    every file under its path as the key; without the key of a file the window stays empty."""
    try:
        files = sorted(path.relative_to(folder).as_posix() for path in folder.rglob("*") if path.is_file())
        data = program.read_bytes()
    except OSError as error:
        return "the built frontend cannot be checked: %s" % error
    renamed = [name for name in files if not FRONTEND_FILE.fullmatch(name)]
    if renamed:
        return "a file of the frontend was renamed during the build: %s" % renamed[0]
    if "index.html" not in files:
        return "the built frontend has no index.html"
    page = (folder / "index.html").read_text(encoding="utf-8")
    linked = re.findall(r"""(?:src|href)="/([^"]+)\"""", page)
    if not any(name.endswith(".js") for name in linked):
        return "the built index.html loads no script"
    missing = [name for name in linked if name not in files]
    # "/index.html" is in every program, embedded or not; the files it loads are the proof.
    missing += [name for name in files if ("/" + name).encode("ascii") not in data]
    if missing:
        return "%s does not carry the frontend file %s" % (program.name, missing[0])
    return None


def build(signing, frontend):
    command = tauri_command("build", "--bundles", "nsis")
    # Gone before the build, so the bundler has to fetch it anew; checked after it.
    bootstrapper = webview2_bootstrapper()
    bootstrapper.unlink(missing_ok=True)
    config_file = None
    try:
        # Relative to tauri.conf.json: Tauri reads "E:/..." as a URL with the scheme "e".
        try:
            dist = Path(os.path.relpath(frontend, TAURI_CONF.parent)).as_posix()
        except ValueError:
            fail("the release folder must be on the same drive as the repository: %s" % frontend)
        config = {**(signing or {}), "build": {"frontendDist": dist}}
        # A file instead of a JSON argument keeps the thumbprint out of the process list; see
        # SIGNING_CONFIG_DIR for why it does not go into the release folder.
        SIGNING_CONFIG_DIR.mkdir(parents=True, exist_ok=True)
        config_file = SIGNING_CONFIG_DIR / (".signing-config-%s.json" % secrets.token_hex(8))
        with open(config_file, "x", encoding="utf-8") as handle:
            json.dump(config, handle)
        command += ["--config", str(config_file)]
        env = build_environment(os.environ, find_cmake(os.environ), find_libclang(os.environ))
        env[FRONTEND_VARIABLE] = str(frontend)
        result = subprocess.run(command, cwd=ROOT, env=env, check=False)
    finally:
        if config_file is not None:
            config_file.unlink(missing_ok=True)
    if result.returncode != 0:
        fail("tauri build failed (exit code %d)" % result.returncode)
    problem = bootstrapper_problem(bootstrapper)
    if problem:
        fail(problem)


def find_setup(built_after):
    # Tauri names the file after productName and the internal version; only this run's output.
    candidates = [
        path for path in BUNDLE_DIR.glob(PRODUCT + "_*_x64-setup.exe") if path.stat().st_mtime >= built_after
    ]
    if len(candidates) != 1:
        fail("expected exactly one new installer in %s, found: %d" % (BUNDLE_DIR, len(candidates)))
    return candidates[0]


def collect(setup, expected_sha256, version, built_commit, signature, feed):
    """Copies the installer to <release folder>/<X.Y.Z-B>/ and writes its updater signature,
    SHA256SUMS.txt, latest.json and BUILD_COMMIT; the copy must have the hash taken right after the
    signature checks. SHA256SUMS.txt lists the installer only: the signature and latest.json are
    for the updater, which checks the installer against the signature itself."""
    # main() checked the release folder minutes ago, before the build; check it again right before
    # writing, so a folder swapped for a link meanwhile does not receive the installer.
    RELEASE_DIR.mkdir(parents=True, exist_ok=True)
    problem = plain_stat_problem(os.lstat(RELEASE_DIR), directory=True)
    if problem:
        fail("%s %s; nothing was collected" % (RELEASE_DIR, problem))
    target = RELEASE_DIR / display(version)
    target.mkdir(exist_ok=False)
    problem = release_folder_problem(target, RELEASE_DIR)
    if problem:
        fail("%s; nothing was collected" % problem)
    name = installer_name(version)
    shutil.copy2(setup, target / name)
    if sha256_hex(target / name) != expected_sha256:
        (target / name).unlink(missing_ok=True)
        fail("%s changed after it was checked; nothing was collected" % setup.name)
    (target / (name + SIGNATURE_SUFFIX)).write_bytes(signature.encode("ascii"))
    write_checksums(target, [name])
    (target / LATEST_NAME).write_bytes(latest_json_bytes(feed))
    (target / BUILD_COMMIT_NAME).write_bytes((built_commit + "\n").encode("ascii"))
    return target, name


def release(version, allow_unsigned, dry_run):
    """--version X.Y.Z: checks, dates the changelog, sets X.Y.Z+B, builds and collects."""
    if os.name != "nt":
        fail("--version builds the Windows installer and runs on Windows only")
    try:
        signing = windows_signing_config(os.environ)
    except SigningError as error:
        fail(str(error))
    problem = unsigned_build_problem(signing, allow_unsigned)
    if problem:
        fail(problem)
    # The updater key and its password before anything changes: a release without them would
    # leave every installed copy without the update.
    updater = updater_signing(os.environ)
    updater_pubkey()
    entries = read_changelog()
    problem = release_problem(version, current_version(), entries, RELEASE_DIR)
    if problem:
        fail(problem)
    entry = find_entry(entries, version)
    if entry is None or changelog_notes(entry) is None:
        fail("changelog entry %s is missing or has no English items" % version)
    existing = version_tags(version)
    if existing:
        fail("tag %s exists already; a released version is never built again" % existing[0])
    if working_tree_dirty():
        fail("the working tree is not clean; commit first, so the build number names the built source")
    check_build_inputs()
    if find_cmake(os.environ) is None:
        fail("CMake not found (PATH, the variable CMAKE or Visual Studio); whisper.cpp needs it")
    if find_libclang(os.environ) is None:
        fail("libclang not found (LIBCLANG_PATH or an LLVM installation); whisper.cpp needs it")
    problem = notices_problem(ROOT)
    if problem:
        fail(problem)

    full = "%s+%d" % (version, build_number())
    built_commit = git("rev-parse", "HEAD")
    _, repo = github_repository()
    url = download_url(repo, tag_name(full), installer_name(full))
    problem = readme_image_problem(README_IMAGES, full)
    if problem:
        fail(problem)
    if dry_run:
        print("Dry run, nothing changed. A release would:")
        print("  date the changelog entry %s and set the version files to %s" % (version, full))
        print("  run: tauri build --bundles nsis%s" % ("" if signing is None else " --config <signing>"))
        print("  sign the installer for the updater: tauri signer sign --app-version %s (key and password found)" % full)
        print(
            "  write %s, its %s, %s, %s and %s"
            % (
                RELEASE_DIR / display(full) / installer_name(full),
                SIGNATURE_SUFFIX,
                CHECKSUMS_NAME,
                LATEST_NAME,
                BUILD_COMMIT_NAME,
            )
        )
        print("  %s announcing %s at %s" % (LATEST_NAME, full, url))
        if signing is None:
            warn_unsigned("The installer")
        return

    if signing is None:
        warn_unsigned("The installer")
    else:
        print("Authenticode code signing active (setting from the environment, values are not printed).")
    # Before anything changes: no build script may run between signing and the check.
    verifier = build_verifier()
    entry["date"] = datetime.date.today().isoformat()
    write_json(CHANGELOG_JSON, entries)
    set_version(full)
    print("Changelog %s dated %s, version %s (shown as %s) set." % (version, entry["date"], full, display(full)))

    started = time.time()
    frontend = new_frontend_folder(RELEASE_DIR)
    try:
        build(signing, frontend)
        problem = frontend_problem(frontend, MAIN_EXE)
    finally:
        shutil.rmtree(frontend, ignore_errors=True)
    if problem:
        fail(problem)
    problem = runtime_problem(MAIN_EXE)
    if problem:
        fail(problem)
    setup = find_setup(started)
    checked_sha256 = sha256_hex(setup)
    if signing is not None:
        # Verify instead of trusting that Tauri signed the installer and the program.
        for path in (setup, MAIN_EXE):
            problem = authenticode_problem(path)
            if problem:
                fail("%s is not validly signed: %s" % (path.name, problem))
        if sha256_hex(setup) != checked_sha256:
            fail("%s changed while its signature was checked" % setup.name)
    signature = sign_update(updater, setup, full, checked_sha256)
    del updater
    published = utc_timestamp(datetime.datetime.now(datetime.timezone.utc))
    feed = latest_json(full, changelog_notes(entry), published, signature, url)
    target, name = collect(setup, checked_sha256, full, built_commit, signature, feed)
    problem = verification_problem(verifier, target / name, target / (name + SIGNATURE_SUFFIX), full)
    if problem:
        fail("%s; delete %s and build again" % (problem, target))
    print()
    print("Done: %s (%s, %s%s, %s, %s)" % (target, name, name, SIGNATURE_SUFFIX, CHECKSUMS_NAME, LATEST_NAME))
    print_commit_hint(VERSION_FILES, "chore(release): %s" % display(full))
    print("Then publish on Forgejo:")
    print("  py -3 tools/release.py --publish forgejo%s" % (" --allow-unsigned" if signing is None else ""))
    print("After the go for GitHub (also after --next):")
    print("  py -3 tools/release.py --publish github --release %s" % version)
    print("Then start the upcoming version:")
    print("  py -3 tools/release.py --next %s" % suggest_next(version))


# ---------------------------------------------------------------------------------------------
# Remotes and pushing

Remote = collections.namedtuple("Remote", "host port owner repo")

_SSH_URL = re.compile(r"^ssh://(?:[^@/]+@)?(\[[^\]]+\]|[^/:@]+)(?::(\d+))?/(.+)$", re.IGNORECASE)
_HTTPS_URL = re.compile(r"^https://([^/@]+@)?(\[[^\]]+\]|[^/:@]+)(?::(\d+))?/(.+)$", re.IGNORECASE)
_SCP_URL = re.compile(r"^(?:[^@/]+@)?([A-Za-z0-9.-]+\.[A-Za-z0-9-]+):(?!/)(.+)$")


def parse_remote_url(url):
    """Remote(host, port, owner, repo) of an ssh://, scp-like or https:// Git URL.

    Raises ValueError without repeating the URL, which may carry credentials.
    """
    url = (url or "").strip()
    match = _SSH_URL.match(url)
    if match:
        host, port, path = match.groups()
    else:
        match = _HTTPS_URL.match(url)
        if match:
            if match.group(1):
                raise ValueError("the remote URL carries credentials; remove them from the Git config")
            host, port, path = match.group(2, 3, 4)
        else:
            match = _SCP_URL.match(url)
            if not match:
                raise ValueError("the remote URL is neither ssh://, https:// nor host:owner/repo")
            host, path = match.groups()
            port = None
    path = path.rstrip("/")
    if path.endswith(".git"):
        path = path[: -len(".git")]
    parts = path.split("/")
    if len(parts) != 2 or not all(REPO_PART.match(part) for part in parts):
        raise ValueError("the remote URL does not end in <owner>/<repository>")
    return Remote(host.lower(), int(port) if port else None, parts[0], parts[1])


def push_command(destination, commit, tag):
    """`git push` arguments for `commit` as main plus `tag`, atomically, to a URL.

    Only URLs: a remote name may have several push URLs (origin pushes to Forgejo and GitHub), so
    `git push origin` would publish on both. Raises ValueError for anything that is no URL.
    """
    if not isinstance(destination, str) or destination.startswith("-"):
        raise ValueError("push destination must be a URL")
    try:
        parse_remote_url(destination)
    except ValueError:
        raise ValueError("push destination must be a URL, never a remote name such as origin") from None
    if not re.match(r"^[0-9a-f]{40}([0-9a-f]{24})?$", commit or ""):
        raise ValueError("push needs a full commit id")
    if not re.match(r"^v\d+\.\d+\.\d+(-\d+)?$", tag or ""):
        raise ValueError("push needs a tag vX.Y.Z-B (or vX.Y.Z of an older release)")
    return [
        "push",
        "--atomic",
        "--porcelain",
        destination,
        "%s:refs/heads/main" % commit,
        "refs/tags/%s:refs/tags/%s" % (tag, tag),
    ]


def push_main_command(destination, commit):
    """`git push` arguments for `commit` as main alone, to a URL; the rules of `push_command`."""
    command = push_command(destination, commit, "v0.0.0")
    return command[:-1]


def remote_main_commit(url):
    """The commit of main at `url`, or None when there is no such branch."""
    listed = git_run("ls-remote", "--heads", url, "refs/heads/main", network=True).stdout.split()
    return listed[0] if listed else None


def contains_commit(ancestor, commit):
    """Whether `commit` contains `ancestor`; False as well when `ancestor` is unknown here."""
    known = git_run("cat-file", "-e", ancestor + "^{commit}", allowed=(0, 1, 128))
    if known.returncode != 0:
        return False
    return git_run("merge-base", "--is-ancestor", ancestor, commit, allowed=(0, 1)).returncode == 0


def remote_tag_exists(url, tag):
    listed = git_run("ls-remote", "--tags", url, "refs/tags/" + tag, network=True).stdout
    return bool(listed.strip())


def remote_version_tags(url, base_version):
    """Every tag of X.Y.Z at `url`, in either form."""
    pattern = "refs/tags/" + legacy_tag_name(base_version)
    listed = git_run("ls-remote", "--tags", url, pattern, pattern + "-*", network=True).stdout
    names = [line.partition("refs/tags/")[2] for line in listed.splitlines()]
    return sorted(name for name in names if is_version_tag(name, base_version))


def local_tag_commit(tag):
    result = git_run("rev-parse", "-q", "--verify", "refs/tags/%s^{commit}" % tag, allowed=(0, 1))
    return result.stdout.strip() if result.returncode == 0 else None


# Settings through which git would send a push or ls-remote somewhere else than the URL given.
REDIRECT_KEYS = r"^(remote\..*\.(url|pushurl)|url\..*\.(insteadof|pushinsteadof))$"
# Settings that choose the programs git hands the SSH connection or credentials to.
CREDENTIAL_KEYS = r"^(core\.sshcommand|core\.askpass|credential\..*)$"


def redirect_config_problems(config_output, host, url):
    """Why the Git config could send a push to `url` elsewhere: a remote whose name looks like a
    URL (git would take it for the remote and use its URLs) or an insteadOf / pushInsteadOf rule
    that mentions `host` or matches the start of `url`. Reads `git config -z --get-regexp`
    output; names the setting, never its value."""
    problems = []
    for record in config_output.split("\0"):
        key, _, value = record.partition("\n")
        lower = key.lower()
        if lower.startswith("remote."):
            name = key[len("remote.") :].rpartition(".")[0]
            if ":" in name or "/" in name:
                problems.append("a remote is named like a URL (%s)" % lower.rpartition(".")[2])
        elif lower.startswith("url."):
            base = key[len("url.") :].rpartition(".")[0]
            rule = lower.rpartition(".")[2]
            if host.lower() in (base + "\n" + value).lower() or (value and url.startswith(value)):
                problems.append("a url.*.%s rule rewrites URLs of %s" % (rule, host))
    return problems


def repository_config_problems(show_origin_output, root, local=False):
    """Settings of CREDENTIAL_KEYS that come from the repository's own config: whoever can write
    the repository could make git start a program with the push credentials. Reads
    `git config --show-origin -z` output. With `local` the output is that of
    `git config --local --includes`, so every file entry counts: .git/config, a file it includes
    from anywhere, and the main repository's config of a linked worktree. Otherwise only files
    inside `root` count."""
    records = show_origin_output.split("\0")
    problems = []
    for origin, entry in zip(records[0::2], records[1::2]):
        if not origin.startswith("file:"):
            continue
        path = Path(origin[len("file:") :])
        if not path.is_absolute():
            path = Path(root) / path
        if local or is_inside(path, root):
            problems.append("%s is set in %s" % (entry.partition("\n")[0], origin[len("file:") :]))
    return problems


def check_push_config(host, url):
    """Aborts when the Git config could redirect the push or hand it to a repository program."""
    listed = git_run("config", "-z", "--get-regexp", REDIRECT_KEYS, allowed=(0, 1))
    problems = redirect_config_problems(listed.stdout if listed.returncode == 0 else "", host, url)
    listed = git_run("config", "--show-origin", "-z", "--get-regexp", CREDENTIAL_KEYS, allowed=(0, 1))
    found = repository_config_problems(listed.stdout if listed.returncode == 0 else "", ROOT)
    listed = git_run(
        "config", "--local", "--includes", "--show-origin", "-z", "--get-regexp", CREDENTIAL_KEYS, allowed=(0, 1)
    )
    found += repository_config_problems(listed.stdout if listed.returncode == 0 else "", ROOT, local=True)
    problems += sorted(set(found))
    if problems:
        fail("the Git config could send the push elsewhere; nothing was pushed:\n  %s" % "\n  ".join(problems))


def anonymized(url):
    """`url` without user information, as git may print it after a push."""
    match = re.match(r"^([a-z][a-z0-9+.-]*://)[^@/]+@(.*)$", url, re.IGNORECASE)
    if match:
        return match.group(1) + match.group(2)
    match = re.match(r"^[^@/:]+@([^/:]+:.*)$", url)
    return match.group(1) if match else url


def porcelain_destination_problem(output, url):
    """Why `git push --porcelain` output does not show a push to exactly `url`, or None."""
    targets = [line[len("To ") :].strip() for line in output.splitlines() if line.startswith("To ")]
    if not targets:
        return "git push reported no destination"
    if any(target not in (url, anonymized(url)) for target in targets):
        return "git pushed to another URL than the expected one; check the Git config"
    return None


def push(url, commit, tag, where, on_failure=""):
    """Pushes `commit` as main and `tag` to `url`; `on_failure` is added to the error message."""
    print("Pushing %s as main and %s to %s ..." % (commit[:12], tag, where))
    run_push(push_command(url, commit, tag), url, where, on_failure)


def run_push(command, url, where, on_failure=""):
    result = git_run(*command, allowed=tuple(range(256)), network=True)
    if result.returncode != 0:
        fail("git push to %s failed: %s%s" % (where, result.stderr.strip(), on_failure))
    output = result.stdout
    problem = porcelain_destination_problem(output, url)
    if problem:
        fail(problem)


# ---------------------------------------------------------------------------------------------
# Forgejo API


class ForgejoError(Exception):
    """A failed API call. Messages never contain the token."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    """Refuses every redirect, so the Authorization header never follows to another URL."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def default_opener():
    return urllib.request.build_opener(
        _NoRedirect(), urllib.request.HTTPSHandler(context=ssl.create_default_context())
    )


def api_base(base_url):
    """The Forgejo URL as the API root (https only, no credentials, query or fragment)."""
    parts = urllib.parse.urlsplit((base_url or "").strip())
    if parts.scheme != "https" or not parts.hostname:
        raise ForgejoError("the Forgejo URL must start with https://")
    if parts.username or parts.password or parts.query or parts.fragment:
        raise ForgejoError("the Forgejo URL must not carry credentials, a query or a fragment")
    return urllib.parse.urlunsplit(("https", parts.netloc, parts.path.rstrip("/"), "", "")) + "/api/v1"


def api_host(base_url):
    return urllib.parse.urlsplit(base_url.strip()).hostname


TOKEN = re.compile(r"^[\x21-\x7e]+$")
ENV_KEY = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def parse_env_text(text):
    """KEY=VALUE pairs of a .env file. Plain text only: no code runs, no variable expansion.
    Blank lines and lines starting with # are skipped, an `export ` prefix is allowed, and one pair
    of matching quotes around the value is removed; an unquoted value ends before " #" (a
    comment). Lines that do not fit are ignored."""
    values = {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[len("export ") :].lstrip()
        key, sep, value = line.partition("=")
        key, value = key.strip(), value.strip()
        if not sep or not ENV_KEY.match(key):
            continue
        if value[:1] in ("'", '"'):
            closing = value.find(value[0], 1)
            if closing > 0:
                value = value[1:closing]
        else:
            value = re.split(r"\s#", value, maxsplit=1)[0].rstrip()
        values[key] = value
    return values


def read_dotenv(path):
    """The pairs of the git-ignored .env in the repository root; {} when it is missing."""
    try:
        return parse_env_text(Path(path).read_text(encoding="utf-8-sig"))
    except FileNotFoundError:
        return {}
    except (OSError, UnicodeDecodeError):
        fail("%s is not readable as UTF-8 text" % Path(path).name)


ForgejoSettings = collections.namedtuple("ForgejoSettings", "base_url url_source token token_source")


def forgejo_settings(environ, dotenv, origin_host):
    """Where the API root and the token come from: FORGEJO_URL and FORGEJO_TOKEN, each from the
    environment first and then from .env; without a URL, https://<host of origin> (an SSH port is
    no web port, so it is left out). The sources are names only, so they can be printed; the
    token itself never is."""
    found = {}
    for name in ("FORGEJO_URL", "FORGEJO_TOKEN"):
        found[name] = (None, None)
        for source, values in (("environment", environ), (".env", dotenv)):
            value = values.get(name, "").strip()
            if value:
                found[name] = (value, "%s from %s" % (name, source))
                break
    base_url, url_source = found["FORGEJO_URL"]
    if not base_url:
        base_url, url_source = "https://%s" % origin_host, "host of origin"
    token, token_source = found["FORGEJO_TOKEN"]
    return ForgejoSettings(base_url, url_source, token, token_source)


def release_request_body(tag, title, notes, prerelease, commit):
    """Body of POST /repos/{owner}/{repo}/releases. Always a draft first: it is published only
    once every file is attached."""
    return {
        "tag_name": tag,
        "target_commitish": commit,
        "name": title,
        "body": notes,
        "draft": True,
        "prerelease": bool(prerelease),
    }


def multipart_body(field, filename, data, boundary=None):
    """(body, content type) of a multipart/form-data upload with one file."""
    if not ASSET_NAME.match(filename):
        raise ValueError("asset names are plain file names")
    while boundary is None or boundary.encode("ascii") in data:
        boundary = "hangar-note-" + secrets.token_hex(16)
    head = (
        '--%s\r\nContent-Disposition: form-data; name="%s"; filename="%s"\r\n'
        "Content-Type: application/octet-stream\r\n\r\n" % (boundary, field, filename)
    ).encode("ascii")
    tail = ("\r\n--%s--\r\n" % boundary).encode("ascii")
    return head + data + tail, "multipart/form-data; boundary=%s" % boundary


class ForgejoClient:
    def __init__(self, base_url, token, owner, repo, opener=None):
        self._api = api_base(base_url)
        if not isinstance(token, str) or not TOKEN.match(token):
            raise ForgejoError("the Forgejo token is missing or contains spaces or control characters")
        if not (REPO_PART.match(owner or "") and REPO_PART.match(repo or "")):
            raise ForgejoError("owner or repository name is not valid")
        self._token = token
        self._opener = opener or default_opener()
        self.repo_path = "/repos/%s/%s" % (owner, repo)

    def _redact(self, text):
        return text.replace(self._token, "***") if self._token else text

    def request(self, method, path, data=None, content_type=None, ok=(200,), missing_ok=False):
        """JSON answer of `method path`; None for 404 when `missing_ok`. Raises ForgejoError."""
        request = urllib.request.Request(self._api + path, data=data, method=method)
        # Unredirected: never copied to a redirect target, should a redirect ever get through.
        request.add_unredirected_header("Authorization", "token " + self._token)
        request.add_header("Accept", "application/json")
        if content_type:
            request.add_header("Content-Type", content_type)
        try:
            with self._opener.open(request, timeout=API_TIMEOUT) as response:
                status, payload = response.status, response.read()
        except urllib.error.HTTPError as error:
            status = error.code
            try:
                payload = error.read() or b""
            except OSError:
                payload = b""
            finally:
                error.close()
        except (urllib.error.URLError, http.client.HTTPException, OSError, ValueError) as error:
            reason = getattr(error, "reason", error)
            raise ForgejoError(self._redact("%s %s failed: %s" % (method, path, reason))) from None
        if status == 404 and missing_ok:
            return None
        if status not in ok:
            raise ForgejoError(
                self._redact("Forgejo answered %d to %s %s: %s" % (status, method, path, _api_message(payload)))
            )
        try:
            return json.loads(payload.decode("utf-8")) if payload else {}
        except (UnicodeDecodeError, ValueError):
            raise ForgejoError("Forgejo answered %s %s with something that is not JSON" % (method, path)) from None

    def repository(self):
        return self.request("GET", self.repo_path)

    def release_by_tag(self, tag):
        return self.request(
            "GET", "%s/releases/tags/%s" % (self.repo_path, urllib.parse.quote(tag, safe="")), missing_ok=True
        )

    def create_release(self, body):
        data = json.dumps(body).encode("utf-8")
        return self.request(
            "POST", self.repo_path + "/releases", data=data, content_type="application/json", ok=(201,)
        )

    def upload_asset(self, release_id, name, data):
        """Uploads exactly `data` as `name`; the server must report the same size."""
        body, content_type = multipart_body("attachment", name, data)
        answer = self.request(
            "POST",
            "%s/releases/%d/assets?name=%s" % (self.repo_path, int(release_id), urllib.parse.quote(name)),
            data=body,
            content_type=content_type,
            ok=(201,),
        )
        if not isinstance(answer, dict) or answer.get("size") != len(data):
            raise ForgejoError("Forgejo stored %s with another size than the local file" % name)
        return answer

    def publish_release(self, release_id):
        data = json.dumps({"draft": False}).encode("utf-8")
        return self.request(
            "PATCH",
            "%s/releases/%d" % (self.repo_path, int(release_id)),
            data=data,
            content_type="application/json",
        )


def repository_push_problem(repository):
    """Why the token may not push to the repository (GET /repos/{owner}/{repo}), or None."""
    permissions = repository.get("permissions") if isinstance(repository, dict) else None
    if not isinstance(permissions, dict) or permissions.get("push") is not True:
        return "the Forgejo token has no push permission for this repository"
    return None


def _api_message(payload):
    try:
        message = json.loads(payload.decode("utf-8")).get("message")
    except (UnicodeDecodeError, ValueError, AttributeError):
        message = None
    if not isinstance(message, str):
        message = payload.decode("utf-8", "replace") if payload else ""
    return message.strip()[:300] or "(no message)"


# ---------------------------------------------------------------------------------------------
# Publishing

Release = collections.namedtuple("Release", "base full target")


def resolve_release(explicit):
    """The built release to publish: X.Y.Z+B from the files while they carry a build number, or the
    one folder X.Y.Z-B in the release folder for `explicit` X.Y.Z (after --next)."""
    parsed = parse_version(current_version())
    if explicit is None:
        if parsed is None or parsed[1] is None:
            fail("the version files carry no build number; name the release with --release X.Y.Z")
        base, full = dotted(parsed[0]), current_version()
    else:
        if not BASE_VERSION.match(explicit):
            fail("--release expects X.Y.Z")
        if parsed is not None and parsed[1] is not None and dotted(parsed[0]) == explicit:
            base, full = explicit, current_version()
        else:
            names = [
                name for name in release_folders(RELEASE_DIR) if re.match(r"^%s-\d+$" % re.escape(explicit), name)
            ]
            if len(names) != 1:
                fail("expected exactly one folder %s-<build> in %s, found: %d" % (explicit, RELEASE_DIR, len(names)))
            base, full = explicit, names[0].replace("-", "+", 1)
    target = RELEASE_DIR / display(full)
    if not target.is_dir():
        fail("%s is missing; build it with --version %s first" % (target, base))
    return Release(base, full, target)


def checked_files(rel):
    """The files to upload as Assets, each read once and checked: the installer first, then (from
    the first release with the updater on) its signature, then the Linux AppImage, its signature
    and the .deb when the Linux step ran (ADR 0035), SHA256SUMS.txt, and latest.json last, the file
    that announces the update."""
    installer = installer_name(rel.full)
    linux_names = linux_names_in(rel.target, rel.full)
    extras = () if linux_names is None else linux_names
    assets, problems = read_release_files(rel.target, installer, RELEASE_DIR, extras)
    if not problems and needs_updater_files(rel.base):
        _, repo = github_repository()
        tag = release_tag(rel.full)
        linux = None
        if linux_names is not None:
            linux = (linux_names[0], download_url(repo, tag, linux_names[0]))
        updater_assets, problems = read_updater_files(
            rel.target,
            installer,
            rel.full,
            download_url(repo, tag, installer),
            updater_pubkey(),
            changelog_notes(released_entry(rel.base)),
            linux,
        )
        if not problems:
            # assets: [installer, SHA256SUMS.txt, AppImage, .deb]; updater_assets: [signature,
            # latest.json, AppImage signature].
            ordered = [assets[0], updater_assets[0]]
            if linux_names is not None:
                ordered += [assets[2], updater_assets[2], assets[3]]
            ordered += [assets[1], updater_assets[1]]
            assets = ordered
            verifier = build_verifier()
            checks = [(installer, updater_assets[0].name)]
            if linux_names is not None:
                checks.append((linux_names[0], updater_assets[2].name))
            for signed_name, signature_name in checks:
                problem = verification_problem(
                    verifier, rel.target / signed_name, rel.target / signature_name, rel.full
                )
                if problem:
                    problems = [problem]
                    break
            if not problems:
                recheck(rel, assets, "while its updater signature was verified")
    if problems:
        fail("%s is not intact:\n  %s" % (rel.target, "\n  ".join(problems)))
    return assets


def recheck(rel, assets, moment):
    """Aborts when a file in the release folder no longer has the bytes that were checked."""
    for asset in assets:
        try:
            data = read_plain_file(rel.target / asset.name)
        except (ValueError, OSError) as error:
            fail("%s %s %s" % (asset.name, error, moment))
        if hashlib.sha256(data).hexdigest() != asset.sha256:
            fail("%s changed %s" % (asset.name, moment))


def signed_and_unchanged(rel, assets, allow_unsigned):
    """Checks the installer's Authenticode signature, then that the checked bytes are still the
    ones on disk, so the signature belongs to what is uploaded."""
    signed = require_signature(rel.target / assets[0].name, allow_unsigned)
    recheck(rel, assets, "while its signature was checked")
    return signed


def build_commit_problem(rel, parent):
    """Why `parent` (the commit before the release commit) is not the built commit, or None."""
    built = read_build_commit(rel.target)
    if built is None:
        return "%s is missing or unreadable" % (rel.target / BUILD_COMMIT_NAME)
    if parent != built:
        return "the release commit does not follow the built commit %s" % built[:12]
    return None


def released_entry(base):
    entry = find_entry(read_changelog(), base)
    if entry is None or entry.get("date") is None:
        fail("changelog entry %s is missing or undated; publish the committed release state" % base)
    return entry


def forgejo_repository():
    """The fetch URL of origin, its parts and the Forgejo settings, once their hosts agree."""
    try:
        origin = git("remote", "get-url", "origin")
        remote = parse_remote_url(origin)
    except ValueError as error:
        fail("origin: %s" % error)
    if remote.host == GITHUB_HOST:
        fail("the fetch URL of origin points at GitHub; Forgejo must come first")
    settings = forgejo_settings(os.environ, read_dotenv(DOTENV), remote.host)
    try:
        api_base(settings.base_url)
    except ForgejoError as error:
        fail("%s (%s)" % (error, settings.url_source))
    if remote.host != (api_host(settings.base_url) or "").lower():
        fail("the fetch URL of origin does not point at the host of the Forgejo URL (%s)" % settings.url_source)
    return origin, remote, settings


def publish_forgejo(rel, prerelease, draft, allow_unsigned, dry_run):
    origin, remote, settings = forgejo_repository()
    if not settings.token:
        fail("no Forgejo token: FORGEJO_TOKEN is set neither in the environment nor in %s" % DOTENV.name)
    print("Forgejo URL: %s; token: %s (value not shown)." % (settings.url_source, settings.token_source))
    if current_version() != rel.full:
        fail(
            "the version files carry %s, not %s; publish on Forgejo from the release commit, before --next"
            % (current_version(), rel.full)
        )
    if git_run("symbolic-ref", "--quiet", "--short", "HEAD", allowed=(0, 1)).stdout.strip() != "main":
        fail("check out main; the release commit goes to main")
    if working_tree_dirty():
        fail("the working tree is not clean; commit the release state first")
    build = parse_version(rel.full)[1]
    changed = git("diff", "--name-only", "-z", "HEAD~1", "HEAD").split("\0")
    problem = release_commit_problem(commit_count(), build, [name for name in changed if name])
    if problem:
        fail(problem)
    problem = build_commit_problem(rel, git("rev-parse", "HEAD~1"))
    if problem:
        fail(problem)
    entry = released_entry(rel.base)
    files = checked_files(rel)
    signed = signed_and_unchanged(rel, files, allow_unsigned)
    notes = release_notes(entry, signed)
    tag = tag_name(rel.full)
    existing = version_tags(rel.base)
    if existing:
        fail("tag %s exists locally already; a release is never overwritten" % existing[0])
    commit = git("rev-parse", "HEAD")
    check_push_config(remote.host, origin)

    print("Release %s from %s, files:" % (release_title(rel.full), commit[:12]))
    for asset in files:
        print("  %s" % asset.name)
    if dry_run:
        print("Dry run, nothing changed. Publishing would:")
        print("  check push permission and that %s exists neither on Forgejo (%s/%s) nor as a release there" % (tag, remote.owner, remote.repo))
        print("  git tag %s %s" % (tag, commit[:12]))
        print("  git %s" % " ".join(push_command(origin, commit, tag)))
        print("  create the release as a draft%s, upload the files, then %s" % (
            " (pre-release)" if prerelease else "",
            "leave it as a draft" if draft else "publish it",
        ))
        return

    client = ForgejoClient(settings.base_url, settings.token, remote.owner, remote.repo)
    try:
        problem = repository_push_problem(client.repository())
        if problem:
            fail(problem)
        for name in (tag, legacy_tag_name(rel.base)):
            if client.release_by_tag(name) is not None:
                fail("Forgejo already has a release %s; a release is never overwritten" % name)
    except ForgejoError as error:
        fail(str(error))
    existing = remote_version_tags(origin, rel.base)
    if existing:
        fail("Forgejo already has the tag %s; a release is never overwritten" % existing[0])

    git("tag", tag, commit)
    push(
        origin,
        commit,
        tag,
        "Forgejo",
        "\nThe push is atomic, so nothing reached Forgejo. Delete the local tag with `git tag -d %s` "
        "before trying again." % tag,
    )
    created = None
    try:
        created = client.create_release(release_request_body(tag, release_title(rel.full), notes, prerelease, commit))
        release_id = created.get("id") if isinstance(created, dict) else None
        if not isinstance(release_id, int) or isinstance(release_id, bool):
            raise ForgejoError("Forgejo created the release but returned no id")
        for asset in files:
            print("Uploading %s ..." % asset.name)
            client.upload_asset(release_id, asset.name, asset.data)
        if not draft:
            created = client.publish_release(release_id)
    except ForgejoError as error:
        state = "The tag %s is pushed" % tag
        if isinstance(created, dict) and created.get("id") is not None:
            state += " and draft release %s exists" % created.get("id")
        fail("%s. %s; finish or delete it in Forgejo before trying again." % (error, state))
    print()
    print("Forgejo release %s %s: %s" % (
        tag,
        "saved as a draft" if draft else ("published as a pre-release" if prerelease else "published"),
        created.get("html_url", "") if isinstance(created, dict) else "",
    ))
    print("After the go for GitHub:")
    print("  " + github_publish_hint(rel.base, signed, prerelease))


def github_publish_hint(base, signed, prerelease):
    """The command for the GitHub step with the same flags as the Forgejo step, so a pre-release
    stays a pre-release there and is never marked as the latest release."""
    return "py -3 tools/release.py --publish github --release %s%s%s" % (
        base,
        " --prerelease" if prerelease else "",
        "" if signed else " --allow-unsigned",
    )


def github_release_commands(gh, tag, repo, files, title, prerelease, draft):
    """The gh commands that publish the built files, as argv lists (never a shell string).

    Draft first and published last, so /releases/latest never shows a release whose files are
    still missing. --verify-tag: the tag is pushed beforehand and gh must not create another.
    The notes come through standard input (`--notes-file -`): a file for them in the release
    folder, which may be shared or synced, could be a planted link or be swapped before gh reads it.
    """
    create = [
        gh, "release", "create", tag, *[str(path) for path in files],
        "--repo", repo,
        "--verify-tag",
        "--title", title,
        "--notes-file", "-",
        "--draft",
    ]
    if prerelease:
        create.append("--prerelease")
    commands = [create]
    if not draft:
        edit = [gh, "release", "edit", tag, "--repo", repo, "--draft=false"]
        if not prerelease:
            edit.append("--latest")
        commands.append(edit)
    return commands


def complete_names(files):
    """The names `--complete` uploads to the draft release: the Linux files and the two files that
    list or announce them. The installer and its signature are on the draft already."""
    linux = [asset.name for asset in files if asset.name.endswith((".AppImage", ".AppImage" + SIGNATURE_SUFFIX, ".deb"))]
    return linux + [CHECKSUMS_NAME, LATEST_NAME]


def github_complete_commands(gh, tag, repo, files, prerelease, draft):
    """The gh commands that complete a draft release with the Linux files, as argv lists. The
    draft is invisible, so replacing SHA256SUMS.txt and latest.json (`--clobber`) is never seen
    half done; publishing comes last, as for a first publication. Without `files` (Windows only)
    there is nothing to upload and only the publication remains."""
    commands = []
    if files:
        commands.append([gh, "release", "upload", tag, *[str(path) for path in files], "--repo", repo, "--clobber"])
    if not draft:
        edit = [gh, "release", "edit", tag, "--repo", repo, "--draft=false"]
        if not prerelease:
            edit.append("--latest")
        commands.append(edit)
    return commands


def quoted(argv):
    """Readable form of an argv list for printing only."""
    return " ".join('"%s"' % arg if (" " in arg or not arg) else arg for arg in argv)


def gh_run(argv, allowed=(0,), input_text=None):
    """Runs gh; `input_text` becomes its standard input, otherwise it reads nothing."""
    result = subprocess.run(
        argv,
        cwd=ROOT,
        env=without_secrets(os.environ, keep=("GH_TOKEN", "GITHUB_TOKEN")),
        **({"input": input_text} if input_text is not None else {"stdin": subprocess.DEVNULL}),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    if result.returncode not in allowed:
        fail("gh %s failed: %s" % (" ".join(argv[1:3]), result.stderr.strip()))
    return result


def publish_github(rel, prerelease, draft, allow_unsigned, dry_run, complete=False, windows_only=False):
    files = checked_files(rel)
    if complete and windows_only:
        if linux_names_in(rel.target, rel.full) is not None:
            fail(
                "--windows-only: %s holds the Linux files already, and latest.json names them; "
                "complete with them (without --windows-only)" % rel.target
            )
    elif complete and linux_names_in(rel.target, rel.full) is None:
        fail(
            "--complete needs the Linux files in %s; run --linux %s first, or publish the draft "
            "with Windows only (--complete --windows-only)" % (rel.target, rel.base)
        )
    signed = signed_and_unchanged(rel, files, allow_unsigned)
    notes = release_notes(released_entry(rel.base), signed)
    tag = release_tag(rel.full)
    commit = local_tag_commit(tag)
    if commit is None:
        fail("tag %s is missing; publish on Forgejo first (--publish forgejo)" % tag)
    problem = build_commit_problem(rel, git("rev-parse", commit + "^1"))
    if problem:
        fail(problem)
    try:
        tagged = json.loads(git("show", "%s:src-tauri/tauri.conf.json" % tag)).get("version")
    except ValueError:
        tagged = None
    if tagged != rel.full:
        fail("tag %s carries version %s, not the built %s" % (tag, tagged, rel.full))

    push_url, repo = github_repository()
    urls = [push_url]
    check_push_config(GITHUB_HOST, urls[0])
    gh = resolve_tool("gh")
    repo = gh_repo(repo)
    if complete:
        complete_github(rel, files, gh, push_url, repo, tag, commit, prerelease, draft, dry_run, windows_only)
        return
    paths = [rel.target / asset.name for asset in files]
    commands = github_release_commands(gh, tag, repo, paths, release_title(rel.full), prerelease, draft)

    print("Release %s from %s to %s, files:" % (release_title(rel.full), commit[:12], repo))
    for asset in files:
        print("  %s" % asset.name)
    if dry_run:
        print("Dry run, nothing changed. Publishing would:")
        print("  check that %s exists neither on GitHub nor as a release there" % tag)
        print("  git %s" % " ".join(push_command(urls[0], commit, tag)))
        for argv in commands:
            print("  %s" % quoted(argv))
        return

    existing = remote_version_tags(urls[0], rel.base)
    if existing:
        fail("GitHub already has the tag %s; a release is never overwritten" % existing[0])
    for name in (tag_name(rel.full), legacy_tag_name(rel.base)):
        view = gh_run([gh, "release", "view", name, "--repo", repo, "--json", "tagName"], allowed=(0, 1))
        if view.returncode == 0:
            fail("GitHub already has a release %s; a release is never overwritten" % name)
        if "not found" not in view.stderr.lower():
            fail("gh release view failed: %s" % view.stderr.strip())

    push(urls[0], commit, tag, "GitHub")
    # gh reads the files from disk itself, so their hashes are checked right before and after.
    recheck(rel, files, "before gh read it")
    gh_run(commands[0], input_text=notes + "\n")
    recheck(rel, files, "while gh uploaded it; delete the draft release on GitHub")
    for argv in commands[1:]:
        gh_run(argv)
    print()
    print("GitHub release %s %s." % (tag, "saved as a draft" if draft else "published"))


def unfinished_run_problem(runs_json):
    """Why a push to GitHub has to wait, from `gh run list --json status`, or None."""
    try:
        runs = json.loads(runs_json)
    except ValueError:
        runs = None
    if not isinstance(runs, list) or not all(isinstance(run, dict) for run in runs):
        return "the output of gh run list is not readable"
    if any(run.get("status") != "completed" for run in runs):
        return "a run on main is not finished; wait for it or cancel it first"
    return None


def push_main(where, dry_run):
    """Pushes the clean HEAD of main without a tag (see "--push-main" above)."""
    if git_run("symbolic-ref", "--quiet", "--short", "HEAD", allowed=(0, 1)).stdout.strip() != "main":
        fail("check out main; only main is pushed")
    if working_tree_dirty():
        fail("the working tree is not clean; commit the fix first")
    commit = git("rev-parse", "HEAD")
    entries = json.loads(git("show", "HEAD:src/changelog.json"))
    released = last_published(entries, RELEASE_DIR)
    tags = version_tags(dotted(released)) if released else []
    if len(tags) > 1:
        fail("several tags for the newest release (%s); a release has exactly one" % ", ".join(tags))
    tag = tags[0] if tags else None
    tagged = local_tag_commit(tag) if tag else None
    if tagged is None or not contains_commit(tagged, commit):
        newest = tag or (legacy_tag_name(dotted(released)) if released else "none yet")
        fail("main does not contain the newest release (%s); publish it first" % newest)
    if where == "forgejo":
        url, remote, _ = forgejo_repository()
        host, name = remote.host, "Forgejo"
    else:
        url, repo = github_repository()
        host, name = GITHUB_HOST, "GitHub"
    check_push_config(host, url)
    # Otherwise main would overtake a release that is still to come there, and its own push of the
    # tagged commit as main would be refused.
    if not remote_tag_exists(url, tag):
        fail("%s does not have the release %s yet; publish it there first" % (name, tag))
    there = remote_main_commit(url)
    if there is None or not contains_commit(there, commit):
        fail("main on %s holds commits that are missing here; fetch and look at them first" % name)
    if there == commit:
        fail("main on %s is at this commit already" % name)
    if where == "github":
        argv = [resolve_tool("gh"), "run", "list", "--repo", gh_repo(repo), "--branch", "main", "--json", "status"]
        problem = unfinished_run_problem(gh_run(argv).stdout)
        if problem:
            fail(problem)
    command = push_main_command(url, commit)
    if dry_run:
        print("Dry run, nothing changed. It would: git %s" % " ".join(command))
        return
    print("Pushing %s as main to %s ..." % (commit[:12], name))
    run_push(command, url, name)
    print("main on %s is at %s." % (name, commit[:12]))


def complete_github(rel, files, gh, push_url, repo, tag, commit, prerelease, draft, dry_run, windows_only=False):
    """--complete: adds the Linux files to the draft release `--publish github --draft` made, then
    publishes it; with `windows_only` nothing is added and the draft with the Windows files is
    published (the way out when the Linux step cannot be finished). The release commit was pushed
    by that step (its CI run built the bundles), so nothing is pushed here; the tag and the draft
    must exist. Before the release is published every expected file must be in the draft with the
    SHA-256 of the checked local file, and nothing else."""
    names = [] if windows_only else complete_names(files)
    paths = [rel.target / name for name in names]
    commands = github_complete_commands(gh, tag, repo, paths, prerelease, draft)
    print("Completing the draft %s on %s from %s with:" % (release_title(rel.full), repo, commit[:12]))
    for name in names or ["(no upload: Windows only)"]:
        print("  %s" % name)
    if dry_run:
        print("Dry run, nothing changed. Completing would:")
        print("  check that GitHub has the tag %s and a draft release %s" % (tag, tag))
        for argv in commands:
            print("  %s" % quoted(argv))
        print("  check that the draft holds exactly %s with their SHA-256 before it is published" % ", ".join(
            asset.name for asset in files))
        return
    if not remote_tag_exists(push_url, tag):
        fail("GitHub has no tag %s; run --publish github --draft first" % tag)
    view = draft_view(gh, repo, tag)
    if windows_only:
        problem = draft_problem(view, files)
    else:
        problem = complete_problem(view, linux_bundle_names(rel.full)[0])
    if problem:
        fail(problem)
    # gh reads the files from disk itself, so their hashes are checked right before and after.
    recheck(rel, files, "before gh read it")
    for argv in commands[: 1 if names else 0]:
        gh_run(argv)
    recheck(rel, files, "while gh uploaded it; the draft release on GitHub holds files that were not checked")
    # What is published is what was checked: every file in the draft, by its hash, nothing extra.
    problem = draft_problem(draft_view(gh, repo, tag), files)
    if problem:
        fail("%s; the release stays a draft" % problem)
    for argv in commands[1 if names else 0 :]:
        gh_run(argv)
    print()
    if windows_only:
        print("GitHub release %s %s with Windows only." % (tag, "left as a draft" if draft else "published"))
    else:
        print("GitHub release %s %s." % (tag, "left as a draft with the Linux files" if draft else "published with the Linux files"))


def draft_view(gh, repo, tag):
    """The GitHub release as a dict {"isDraft": bool, "assets": [{"name", "digest"}]} from gh. An
    asset without a digest in gh's output gets it from the REST API (its apiUrl); one that still
    has none keeps None, which draft_problem refuses."""
    text = gh_run([gh, "release", "view", tag, "--repo", repo, "--json", "isDraft,assets"]).stdout
    try:
        view = json.loads(text)
    except ValueError:
        return None
    if not isinstance(view, dict) or not isinstance(view.get("assets"), list):
        return None
    for asset in view["assets"]:
        if not isinstance(asset, dict) or asset.get("digest"):
            continue
        api_url = asset.get("apiUrl")
        prefix = "https://api.%s/repos/%s/releases/assets/" % (GITHUB_HOST, repo.split("/", 1)[1])
        if isinstance(api_url, str) and api_url.startswith(prefix) and api_url[len(prefix):].isdigit():
            answer = gh_run([gh, "api", "--hostname", GITHUB_HOST, api_url[len("https://api.%s/" % GITHUB_HOST):]], allowed=(0, 1))
            try:
                asset["digest"] = json.loads(answer.stdout).get("digest") if answer.returncode == 0 else None
            except (ValueError, AttributeError):
                asset["digest"] = None
    return view


def draft_problem(view, files):
    """Why the release in `view` (draft_view) is not a draft holding exactly `files` (Assets) with
    their SHA-256, or None. A release that is published already is never changed."""
    if not isinstance(view, dict) or not isinstance(view.get("assets"), list):
        return "the output of gh release view is not readable"
    if view.get("isDraft") is not True:
        return "the GitHub release is published already; a published release is never changed"
    found = {}
    for asset in view["assets"]:
        name = asset.get("name") if isinstance(asset, dict) else None
        if not isinstance(name, str) or name in found:
            return "the draft release lists a file twice or without a name"
        found[name] = asset.get("digest")
    expected = {asset.name: asset.sha256 for asset in files}
    if set(found) != set(expected):
        missing = sorted(set(expected) - set(found))
        extra = sorted(set(found) - set(expected))
        return "the draft release does not hold exactly the checked files (missing: %s; unexpected: %s)" % (
            ", ".join(missing) or "none",
            ", ".join(extra) or "none",
        )
    for name, sha256 in expected.items():
        if found[name] != "sha256:" + sha256:
            return "%s in the draft release does not have the checked SHA-256 (or GitHub reports none)" % name
    return None


def complete_problem(view, appimage_name):
    """Why the GitHub release in `view` (draft_view) cannot be completed with the Linux files, or
    None: it must be a draft (a published release is never changed) that does not hold the
    AppImage yet."""
    if not isinstance(view, dict) or not isinstance(view.get("assets"), list):
        return "the output of gh release view is not readable"
    if view.get("isDraft") is not True:
        return "the GitHub release is published already; a published release is never changed"
    if any(isinstance(asset, dict) and asset.get("name") == appimage_name for asset in view["assets"]):
        return "the draft release has the Linux files already; delete them there first"
    return None


# ---------------------------------------------------------------------------------------------


def main():
    parser = argparse.ArgumentParser(description="Build and publish a Hangar Note release")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--version", metavar="X.Y.Z", help="date the changelog, set X.Y.Z+B and build")
    mode.add_argument("--publish", choices=("forgejo", "github"), help="upload the built release")
    mode.add_argument("--next", metavar="X.Y.Z", help="after a release: start the upcoming version")
    mode.add_argument(
        "--push-main", choices=("forgejo", "github"), help="push main without a release, for a fix of a red CI run"
    )
    mode.add_argument(
        "--linux",
        metavar="X.Y.Z",
        help="after --publish github --draft: sign and add the Linux bundles of the CI run of the release commit",
    )
    parser.add_argument(
        "--linux-bundles", metavar="FOLDER", help="with --linux: take the AppImage and the .deb from this folder"
    )
    parser.add_argument(
        "--complete",
        action="store_true",
        help="with --publish github: add the Linux files to the draft release and publish it",
    )
    parser.add_argument(
        "--windows-only",
        action="store_true",
        help="with --complete: publish the draft with the Windows files only (no upload, no push)",
    )
    parser.add_argument("--release", metavar="X.Y.Z", help="with --publish: the built release to upload")
    parser.add_argument("--prerelease", action="store_true", help="with --publish: mark it as a pre-release")
    parser.add_argument("--draft", action="store_true", help="with --publish: leave the release as a draft")
    parser.add_argument(
        "--allow-unsigned", action="store_true", help="build or publish without Authenticode (prints a warning)"
    )
    parser.add_argument("--dry-run", action="store_true", help="only show what would happen")
    args = parser.parse_args()
    # Windows would otherwise search the working folder for programs before PATH, also in every
    # child process.
    os.environ["NoDefaultCurrentDirectoryInExePath"] = "1"

    if args.publish is None and (args.release or args.draft or (args.prerelease and args.linux is None)):
        fail("--release, --prerelease and --draft work only with --publish (--prerelease also with --linux)")
    if args.complete and args.publish != "github":
        fail("--complete works only with --publish github")
    if args.windows_only and not args.complete:
        fail("--windows-only works only with --complete")
    if args.linux_bundles is not None and args.linux is None:
        fail("--linux-bundles works only with --linux")
    # Every mode reads or writes the release folder (--next and --version compare with the
    # released versions in it), so it is settled first, also for a dry run.
    global RELEASE_DIR
    try:
        RELEASE_DIR = release_dir(os.environ, read_dotenv(DOTENV), ROOT)
    except ReleaseDirError as error:
        fail(str(error))
    if args.next is not None:
        if args.allow_unsigned:
            fail("--allow-unsigned does not apply to --next")
        prepare_next(args.next, args.dry_run)
    elif args.push_main is not None:
        if args.allow_unsigned:
            fail("--allow-unsigned does not apply to --push-main")
        push_main(args.push_main, args.dry_run)
    elif args.version is not None:
        release(args.version, args.allow_unsigned, args.dry_run)
    elif args.linux is not None:
        add_linux(args.linux, args.linux_bundles, args.dry_run, args.prerelease, args.allow_unsigned)
    elif args.publish == "forgejo":
        if args.complete:
            fail("--complete works only with --publish github")
        publish_forgejo(resolve_release(args.release), args.prerelease, args.draft, args.allow_unsigned, args.dry_run)
    else:
        publish_github(
            resolve_release(args.release),
            args.prerelease,
            args.draft,
            args.allow_unsigned,
            args.dry_run,
            args.complete,
            args.windows_only,
        )


if __name__ == "__main__":
    main()
