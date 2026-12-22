"""Checks the shell patterns of the linux-bundle job in .github/workflows/ci.yml.

The patterns are read from the workflow itself and run against lines in the form `dpkg-deb -c`
prints them, with the product name "Hangar Note" that holds a space.
"""

import re
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parent.parent / ".github" / "workflows" / "ci.yml"

LINE = "-rw-r--r-- root/root {size} 2026-12-20 01:00 {prefix}{path}"


def listing(paths, prefix="./"):
    return "\n".join(LINE.format(size=100, prefix=prefix, path=path) for path in paths)


def pattern(name):
    text = WORKFLOW.read_text(encoding="utf-8")
    found = re.search(rf"^\s*{name}='([^']+)'$", text, re.MULTILINE)
    assert found, f"{name} is not set in ci.yml"
    return found.group(1)


def matches(regex, contents):
    # The workflow runs: grep -Eq " (\./)?$pattern$"
    return re.search(rf" (\./)?{regex}$", contents, re.MULTILINE) is not None


class DebPatternsTest(unittest.TestCase):
    PATHS = [
        "usr/bin/hangar-note",
        "usr/share/applications/Hangar Note.desktop",
        "usr/lib/Hangar Note/THIRD_PARTY_NOTICES.md",
    ]

    def test_the_desktop_file_with_a_space_is_found(self):
        for prefix in ("./", ""):
            self.assertTrue(matches(pattern("desktop_pattern"), listing(self.PATHS, prefix)))

    def test_the_notices_below_a_folder_with_a_space_are_found(self):
        for prefix in ("./", ""):
            self.assertTrue(matches(pattern("notices_pattern"), listing(self.PATHS, prefix)))

    def test_a_package_without_the_files_does_not_match(self):
        contents = listing(["usr/bin/hangar-note", "usr/share/doc/hangar-note/copyright"])
        self.assertFalse(matches(pattern("desktop_pattern"), contents))
        self.assertFalse(matches(pattern("notices_pattern"), contents))

    def test_other_places_do_not_count(self):
        contents = listing(
            [
                "usr/share/applications/sub/Hangar Note.desktop",
                "usr/lib/Hangar Note/sub/THIRD_PARTY_NOTICES.md",
                "usr/share/applications/Hangar Note.desktop.bak",
            ]
        )
        self.assertFalse(matches(pattern("desktop_pattern"), contents))
        self.assertFalse(matches(pattern("notices_pattern"), contents))


class ToolHashesTest(unittest.TestCase):
    def test_the_pinned_hashes_are_sha256_values(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        for name in (
            "APPRUN_SHA256",
            "LINUXDEPLOY_SHA256",
            "LINUXDEPLOY_PLUGIN_APPIMAGE_SHA256",
            "RUNTIME_SHA256",
        ):
            found = re.search(rf"^\s*{name}: ([0-9a-f]+)$", text, re.MULTILINE)
            self.assertIsNotNone(found, name)
            self.assertEqual(len(found.group(1)), 64, name)

    def test_the_runtime_is_pinned_handed_over_by_path_and_checked_again(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        # A dated release, never the rolling one.
        self.assertIn("type2-runtime/releases/download/20251108/runtime-x86_64", text)
        self.assertNotIn("type2-runtime/releases/download/continuous", text)
        # Handed to the build by an absolute path (a $HOME based one).
        self.assertRegex(text, r'export LDAI_RUNTIME_FILE="\$HOME/\.cache/tauri/runtime-x86_64"')
        # No search of a build log (the bundler hides that output); the AppImage's own start is
        # compared with the pinned runtime by the type2-runtime commit mark.
        self.assertNotIn("Downloading runtime file", text)
        self.assertNotIn("tee ", text)
        self.assertIn("RUNTIME_ID: type2-runtime/commit/dd6cebe", text)
        self.assertIn('head -c "$(stat -c %s "$runtime")" "$image"', text)
        self.assertIn("type2-runtime/commit/[0-9a-f]*", text)
        self.assertIn('[ "$built_mark" != "$pinned_mark" ]', text)
        # `head | grep -q` under pipefail would fail by SIGPIPE.
        self.assertNotRegex(text, r"head [^\n]*\| *grep -q")
        # The runtime is checked after the build as well as when it is fetched.
        self.assertGreaterEqual(text.count("$RUNTIME_SHA256"), 2)
        build_at = text.index("pnpm tauri build")
        self.assertIn('"$RUNTIME_SHA256  $tools/runtime-x86_64"', text[build_at:])


def linux_job():
    text = WORKFLOW.read_text(encoding="utf-8")
    header = "\n  linux-bundle:\n"
    start = text.index(header)
    body = start + len(header)
    following = re.search(r"^  [a-z][a-z0-9-]*:\n", text[body:], re.MULTILINE)
    end = body + following.start() if following else len(text)
    return text[start:end]


class ProvenanceTest(unittest.TestCase):
    def test_only_the_bundle_job_may_write_attestations_and_only_those(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        top = text.split("\njobs:\n")[0]
        self.assertRegex(top, r"(?m)^permissions:\n  contents: read\n(?!  )")
        job = linux_job()
        found = re.search(r"(?m)^    permissions:\n((?:      .+\n)+)", job)
        self.assertIsNotNone(found)
        granted = dict(line.strip().split(": ") for line in found.group(1).splitlines())
        self.assertEqual(
            granted, {"contents": "read", "id-token": "write", "attestations": "write"}
        )
        self.assertEqual(text.count("attestations: write"), 1)

    def test_the_attest_action_is_pinned_by_commit_and_names_the_bundles(self):
        job = linux_job()
        found = re.search(r"uses: actions/attest-build-provenance@([^\s]+) # (\S+)", job)
        self.assertIsNotNone(found)
        self.assertRegex(found.group(1), r"^[0-9a-f]{40}$")
        self.assertRegex(job, r"(?s)subject-path: \|.*bundle/appimage/\*\.AppImage")
        self.assertRegex(job, r"(?s)subject-path: \|.*bundle/deb/\*\.deb")

    def test_the_compiler_of_the_bundle_job_is_a_fixed_version(self):
        found = re.search(r"toolchain: (\S+)", linux_job())
        self.assertIsNotNone(found)
        self.assertRegex(found.group(1), r"^\d+\.\d+\.\d+$")

    def test_the_library_list_carries_hashes(self):
        self.assertRegex(linux_job(), r"-print0 \| sort -z \| xargs -0 -r sha256sum")


if __name__ == "__main__":
    unittest.main()
