"""Tests for the pure functions in tools/release.py. No network, no build, no push.

Run: py -3 -m unittest discover tools
"""
import contextlib
import io
import json
import shutil
import struct
import subprocess
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from unittest import mock

import release

THUMB = "a1b2c3d4e5f60718293a4b5c6d7e8f9011223344"
FAKE_TOKEN = "fake-token-0123456789abcdef"
COMMIT = "0123456789abcdef0123456789abcdef01234567"
# Test files stay inside the project (tests/.tmp is git-ignored), never in the system temp folder.
TMP = release.ROOT / "tests" / ".tmp" / "release"


def fresh_folder(name):
    folder = TMP / name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    return folder


def quiet_fail(test, function, *args):
    """Runs `function`, expects fail() and returns what it printed to stderr."""
    stderr = io.StringIO()
    with contextlib.redirect_stderr(stderr), test.assertRaises(SystemExit):
        function(*args)
    return stderr.getvalue()


class WindowsSigningConfigTest(unittest.TestCase):
    def test_no_variables_means_unsigned(self):
        self.assertIsNone(release.windows_signing_config({}))

    def test_thumbprint_with_default_timestamp(self):
        config = release.windows_signing_config({"HANGAR_NOTE_CERT_THUMBPRINT": THUMB})
        self.assertEqual(
            config["bundle"]["windows"],
            {
                "certificateThumbprint": THUMB.upper(),
                "digestAlgorithm": "sha256",
                "timestampUrl": "http://time.certum.pl",
                "tsp": True,
            },
        )

    def test_hangar_variables_do_not_count(self):
        self.assertIsNone(release.windows_signing_config({"HANGAR_CERT_THUMBPRINT": THUMB}))

    def test_invalid_thumbprint_without_value_in_message(self):
        with self.assertRaises(release.SigningError) as caught:
            release.windows_signing_config({"HANGAR_NOTE_CERT_THUMBPRINT": "secret-looking-value"})
        self.assertNotIn("secret-looking-value", str(caught.exception))

    def test_both_variants_exclude_each_other(self):
        env = {"HANGAR_NOTE_CERT_THUMBPRINT": THUMB, "HANGAR_NOTE_SIGN_COMMAND": '["a", "%1"]'}
        with self.assertRaises(release.SigningError):
            release.windows_signing_config(env)

    def test_sign_command_as_argv(self):
        env = {"HANGAR_NOTE_SIGN_COMMAND": '["C:/Program Files/sign.exe", "sign", "%1"]'}
        self.assertEqual(
            release.windows_signing_config(env),
            {"bundle": {"windows": {"signCommand": {"cmd": "C:/Program Files/sign.exe", "args": ["sign", "%1"]}}}},
        )

    def test_sign_command_as_shell_string_rejected(self):
        with self.assertRaises(release.SigningError):
            release.windows_signing_config({"HANGAR_NOTE_SIGN_COMMAND": "signtool sign %1"})

    def test_timestamp_url_and_tsp(self):
        env = {
            "HANGAR_NOTE_CERT_THUMBPRINT": THUMB,
            "HANGAR_NOTE_TIMESTAMP_URL": "https://ts.example.org/rfc3161",
            "HANGAR_NOTE_TIMESTAMP_TSP": "0",
        }
        windows = release.windows_signing_config(env)["bundle"]["windows"]
        self.assertEqual((windows["timestampUrl"], windows["tsp"]), ("https://ts.example.org/rfc3161", False))
        with self.assertRaises(release.SigningError):
            release.windows_signing_config({**env, "HANGAR_NOTE_TIMESTAMP_TSP": "2"})


class UnsignedTest(unittest.TestCase):
    def test_unsigned_build_needs_the_flag(self):
        self.assertIn("--allow-unsigned", release.unsigned_build_problem(None, False))
        self.assertIsNone(release.unsigned_build_problem(None, True))
        self.assertIsNone(release.unsigned_build_problem({"bundle": {}}, False))

    def test_unsigned_publish_aborts_without_the_flag(self):
        with mock.patch.object(release, "authenticode_problem", return_value="signature status NotSigned"):
            message = quiet_fail(self, release.require_signature, Path("x.exe"), False)
            self.assertIn("--allow-unsigned", message)
            with contextlib.redirect_stdout(io.StringIO()) as out:
                self.assertFalse(release.require_signature(Path("x.exe"), True))
            self.assertIn("WARNING", out.getvalue())

    def test_signed_installer_passes(self):
        with mock.patch.object(release, "authenticode_problem", return_value=None), contextlib.redirect_stdout(
            io.StringIO()
        ):
            self.assertTrue(release.require_signature(Path("x.exe"), False))

    def test_signature_report(self):
        self.assertIsNone(release.signature_problem('{"Status":"Valid","Timestamped":true}'))
        self.assertIn("NotSigned", release.signature_problem('{"Status":"NotSigned","Timestamped":false}'))
        self.assertIn("timestamp", release.signature_problem('{"Status":"Valid","Timestamped":false}'))
        self.assertIn("not readable", release.signature_problem("garbage"))

    def test_unsigned_notes_warn_users(self):
        entry = {"version": "0.1.0", "items": [{"en": "First release.", "de": "Erste Version."}]}
        self.assertEqual(release.release_notes(entry, True), "- First release.")
        self.assertIn("SHA256SUMS.txt", release.release_notes(entry, False))


class EnvironmentTest(unittest.TestCase):
    def test_secrets_never_reach_child_processes(self):
        env = {
            "PATH": "p",
            "forgejo_token": "x",
            "NPM_TOKEN": "x",
            "GH_TOKEN": "x",
            "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": "x",
            "HANGAR_NOTE_CERT_THUMBPRINT": THUMB,
            "HANGAR_NOTE_SIGN_COMMAND": "[]",
            "SERVICE_API_KEY": "x",
            "AWS_SECRET_ACCESS_KEY": "x",
            "Some_Password": "x",
            "OTHER_SECRET": "x",
        }
        self.assertEqual(release.without_secrets(env), {"PATH": "p"})
        self.assertEqual(release.without_secrets(env, keep=("GH_TOKEN",)), {"PATH": "p", "GH_TOKEN": "x"})

    def test_git_keeps_ssh_settings_only_for_network_calls(self):
        env = {"PATH": "p", "GIT_DIR": "elsewhere", "GIT_SSH_COMMAND": "ssh -i k", "FORGEJO_TOKEN": "x"}
        self.assertEqual(release.git_environment(env), {"PATH": "p"})
        self.assertEqual(release.git_environment(env, allow_ssh=True), {"PATH": "p", "GIT_SSH_COMMAND": "ssh -i k"})


class DotenvTest(unittest.TestCase):
    def test_parser_reads_plain_pairs_only(self):
        text = (
            "# comment\n"
            "\n"
            "FORGEJO_TOKEN=fake-value-1\n"
            "export FORGEJO_URL = \"https://forge.example.invalid\"\n"
            "QUOTED='a b'\n"
            "NOT A KEY=1\n"
            "no_equals_sign\n"
            "EXPANDED=$HOME/x\n"
        )
        self.assertEqual(
            release.parse_env_text(text),
            {
                "FORGEJO_TOKEN": "fake-value-1",
                "FORGEJO_URL": "https://forge.example.invalid",
                "QUOTED": "a b",
                "EXPANDED": "$HOME/x",
            },
        )

    def test_inline_comments_end_unquoted_values_only(self):
        text = 'A=fake-a # note\nB="fake #b" # note\nC=fake#c\nD=\'x\' trailing\n'
        self.assertEqual(
            release.parse_env_text(text), {"A": "fake-a", "B": "fake #b", "C": "fake#c", "D": "x"}
        )

    def test_crlf_and_bom(self):
        folder = fresh_folder("dotenv")
        (folder / ".env").write_bytes("\ufeffFORGEJO_TOKEN=fake-value-2\r\nB=2\r\n".encode("utf-8"))
        self.assertEqual(release.read_dotenv(folder / ".env"), {"FORGEJO_TOKEN": "fake-value-2", "B": "2"})
        self.assertEqual(release.read_dotenv(folder / "missing.env"), {})

    def test_token_from_environment_then_dotenv(self):
        settings = release.forgejo_settings({"FORGEJO_TOKEN": "from-env"}, {"FORGEJO_TOKEN": "from-file"}, "h.invalid")
        self.assertEqual((settings.token, settings.token_source), ("from-env", "FORGEJO_TOKEN from environment"))
        settings = release.forgejo_settings({}, {"FORGEJO_TOKEN": "from-file"}, "h.invalid")
        self.assertEqual((settings.token, settings.token_source), ("from-file", "FORGEJO_TOKEN from .env"))
        self.assertIsNone(release.forgejo_settings({"OTHER_TOKEN": "x"}, {}, "h.invalid").token)

    def test_url_order_and_fallback_without_ssh_port(self):
        settings = release.forgejo_settings(
            {"FORGEJO_URL": "https://env.invalid"}, {"FORGEJO_URL": "https://file.invalid"}, "h.invalid"
        )
        self.assertEqual((settings.base_url, settings.url_source), ("https://env.invalid", "FORGEJO_URL from environment"))
        settings = release.forgejo_settings({}, {"FORGEJO_URL": "https://file.invalid"}, "h.invalid")
        self.assertEqual(settings.base_url, "https://file.invalid")
        settings = release.forgejo_settings({}, {}, "forge.example.invalid")
        self.assertEqual((settings.base_url, settings.url_source), ("https://forge.example.invalid", "host of origin"))

    def test_sources_never_contain_the_token(self):
        settings = release.forgejo_settings({"FORGEJO_TOKEN": FAKE_TOKEN}, {}, "h.invalid")
        self.assertNotIn(FAKE_TOKEN, settings.token_source + settings.url_source)


class RemoteUrlTest(unittest.TestCase):
    def test_ssh_with_port(self):
        self.assertEqual(
            release.parse_remote_url("ssh://git@forge.example.invalid:2222/owner/hangar-note.git"),
            release.Remote("forge.example.invalid", 2222, "owner", "hangar-note"),
        )

    def test_scp_form(self):
        self.assertEqual(
            release.parse_remote_url("git@github.com:owner/hangar-note.git"),
            release.Remote("github.com", None, "owner", "hangar-note"),
        )

    def test_https(self):
        self.assertEqual(
            release.parse_remote_url("https://Forge.Example.invalid/owner/repo/"),
            release.Remote("forge.example.invalid", None, "owner", "repo"),
        )

    def test_credentials_are_refused_without_echo(self):
        with self.assertRaises(ValueError) as caught:
            release.parse_remote_url("https://user:%s@forge.example.invalid/o/r.git" % FAKE_TOKEN)
        self.assertNotIn(FAKE_TOKEN, str(caught.exception))

    def test_bad_forms(self):
        for url in ("origin", "", "https://h.invalid/only-owner", "ssh://h.invalid/a/b/c", "file:///c/repo", "C:\\repo"):
            with self.subTest(url=url), self.assertRaises(ValueError):
                release.parse_remote_url(url)


class PushCommandTest(unittest.TestCase):
    URL = "ssh://git@forge.example.invalid:2222/owner/repo.git"

    def test_never_a_remote_name(self):
        for destination in ("origin", "github", "--mirror", "-o"):
            with self.subTest(destination=destination), self.assertRaises(ValueError):
                release.push_command(destination, COMMIT, "v0.1.0")

    def test_main_and_tag_atomically_to_a_url(self):
        self.assertEqual(
            release.push_command(self.URL, COMMIT, "v0.1.0"),
            ["push", "--atomic", "--porcelain", self.URL, COMMIT + ":refs/heads/main", "refs/tags/v0.1.0:refs/tags/v0.1.0"],
        )

    def test_needs_a_full_commit_and_a_version_tag(self):
        with self.assertRaises(ValueError):
            release.push_command(self.URL, "HEAD", "v0.1.0")
        with self.assertRaises(ValueError):
            release.push_command(self.URL, COMMIT, "main")
        for tag in ("v0.1", "v0.1.0-", "v0.1.0+14", "v0.1.0-rc1"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                release.push_command(self.URL, COMMIT, tag)

    def test_takes_a_tag_with_the_build_number(self):
        self.assertEqual(
            release.push_command(self.URL, COMMIT, "v0.1.0-14")[-1], "refs/tags/v0.1.0-14:refs/tags/v0.1.0-14"
        )


class PushMainTest(unittest.TestCase):
    URL = "git@github.com:owner/repo.git"
    OLD = "f" * 40

    def push(
        self, where="github", branch="main", dirty=False, there=OLD, unknown=(), unrelated=(), tags=True, runs="[]",
        config=None, dry_run=False, tag="v0.11.0",
    ):
        """Runs push_main with a git that knows every commit but `unknown` and takes all but
        `unrelated` for ancestors; returns the pushes and what fail() printed."""
        pushed = []
        self.checked = []
        self.gh_calls = []

        def fake_check(host, url):
            self.checked.append((host, url))
            if config:
                release.fail(config)

        def fake_gh_run(argv):
            self.gh_calls.append(argv)
            return mock.Mock(stdout=runs)

        def fake_git_run(*args, allowed=(0,), network=False):
            if args[0] == "symbolic-ref":
                return mock.Mock(returncode=0, stdout=branch + "\n")
            if args[:2] == ("ls-remote", "--tags"):
                return mock.Mock(returncode=0, stdout="x\t%s\n" % args[3] if tags else "")
            if args[0] == "ls-remote":
                return mock.Mock(returncode=0, stdout="%s\trefs/heads/main\n" % there if there else "")
            if args[0] == "cat-file":
                return mock.Mock(returncode=128 if args[2].startswith(tuple(unknown) or ("-",)) else 0)
            if args[0] == "merge-base":
                return mock.Mock(returncode=1 if args[2].startswith(tuple(unrelated) or ("-",)) else 0)
            if args[0] == "push":
                pushed.append(args)
                return mock.Mock(returncode=0, stdout="To %s\n" % args[3])
            raise AssertionError(args)

        fakes = {
            "git_run": fake_git_run,
            "git": lambda *args: COMMIT if args[0] == "rev-parse" else tag if args[0] == "tag" else "[]",
            "working_tree_dirty": lambda: dirty,
            "last_published": lambda entries, folder: (0, 11, 0),
            "local_tag_commit": lambda name: "a" * 40 if name == tag else None,
            "github_repository": lambda: (self.URL, "owner/repo"),
            "forgejo_repository": lambda: (PushCommandTest.URL, mock.Mock(host="forge.example.invalid"), None),
            "check_push_config": fake_check,
            "resolve_tool": lambda name: name,
            "gh_run": fake_gh_run,
            "RELEASE_DIR": TMP,
        }
        stderr = io.StringIO()
        with mock.patch.multiple(release, **fakes), contextlib.redirect_stdout(io.StringIO()):
            with contextlib.redirect_stderr(stderr), contextlib.suppress(SystemExit):
                release.push_main(where, dry_run)
        return pushed, stderr.getvalue()

    def test_pushes_main_alone_to_the_url(self):
        cases = (("github", "github.com", self.URL), ("forgejo", "forge.example.invalid", PushCommandTest.URL))
        for where, host, url in cases:
            with self.subTest(where=where):
                pushed, error = self.push(where)
                self.assertEqual(error, "")
                self.assertEqual(pushed, [("push", "--atomic", "--porcelain", url, COMMIT + ":refs/heads/main")])
                self.assertEqual(self.checked, [(host, url)])

    def test_finds_the_newest_release_by_a_tag_with_the_build_number(self):
        pushed, error = self.push(tag="v0.11.0-300")
        self.assertEqual((len(pushed), error), (1, ""))
        self.assertIn("does not have the release v0.11.0-300 yet", self.push(tag="v0.11.0-300", tags=False)[1])

    def test_asks_for_every_run_on_main_of_the_repository(self):
        self.push()
        self.assertEqual(
            self.gh_calls,
            [["gh", "run", "list", "--repo", "github.com/owner/repo", "--branch", "main", "--json", "status"]],
        )

    def test_refusals_push_nothing(self):
        cases = (
            ({"branch": "topic"}, "check out main"),
            ({"dirty": True}, "not clean"),
            ({"unknown": ("a",)}, "newest release (v0.11.0)"),
            ({"unknown": ("f",)}, "missing here"),
            ({"unrelated": ("a",)}, "newest release (v0.11.0)"),
            ({"unrelated": ("f",)}, "missing here"),
            ({"tags": False}, "does not have the release v0.11.0 yet"),
            ({"config": "bad config"}, "bad config"),
            ({"there": None}, "missing here"),
            ({"there": COMMIT}, "at this commit already"),
            ({"runs": '[{"status": "completed"}, {"status": "queued"}]'}, "not finished"),
            ({"runs": "oops"}, "not readable"),
        )
        for options, message in cases:
            with self.subTest(options=options):
                pushed, error = self.push(**options)
                self.assertEqual(pushed, [])
                self.assertIn(message, error)

    def test_a_dry_run_pushes_nothing(self):
        self.assertEqual(self.push(dry_run=True), ([], ""))

    def test_never_a_remote_name(self):
        with self.assertRaises(ValueError):
            release.push_main_command("origin", COMMIT)


class PushConfigTest(unittest.TestCase):
    URL = "ssh://git@forge.example.invalid:2222/owner/repo.git"
    HOST = "forge.example.invalid"

    def test_remote_named_like_a_url(self):
        output = "remote.ssh://git@forge.example.invalid:2222/owner/repo.git.url\nssh://other.invalid/x/y\0"
        problems = release.redirect_config_problems(output, self.HOST, self.URL)
        self.assertEqual(len(problems), 1)
        self.assertNotIn("other.invalid", problems[0])

    def test_insteadof_rules_for_the_host(self):
        for output in (
            "url.ssh://evil.invalid/.pushinsteadof\nssh://git@forge.example.invalid\0",
            "url.ssh://git@forge.example.invalid:2222/.insteadof\nforge:\0",
            "url.https://elsewhere.invalid/.insteadof\nssh://git@\0",
        ):
            with self.subTest(output=output):
                self.assertEqual(len(release.redirect_config_problems(output, self.HOST, self.URL)), 1)

    def test_unrelated_settings_pass(self):
        output = (
            "remote.origin.url\nssh://git@forge.example.invalid:2222/owner/repo.git\0"
            "remote.github.pushurl\ngit@github.com:owner/repo.git\0"
            "url.https://github.com/.insteadof\ngh:\0"
        )
        self.assertEqual(release.redirect_config_problems(output, self.HOST, self.URL), [])
        self.assertEqual(len(release.redirect_config_problems(output, "github.com", "git@github.com:owner/repo.git")), 1)

    def test_credential_programs_from_the_repository_are_refused(self):
        root = release.ROOT
        output = (
            "file:C:/Program Files/Git/etc/gitconfig\0credential.helper\nmanager\0"
            "file:.git/config\0core.sshcommand\nssh -i key\0"
            "file:%s\0core.askpass\nx\0"
            "command line:\0credential.helper\nx\0"
        ) % (root / ".git" / "extra.config").as_posix()
        problems = release.repository_config_problems(output, root)
        self.assertEqual(len(problems), 2)
        self.assertTrue(problems[0].startswith("core.sshcommand"))
        self.assertTrue(all("ssh -i key" not in problem for problem in problems))

    def test_local_config_counts_also_from_files_outside_the_repository(self):
        # `git config --local --includes`: an included file outside the repository and the main
        # repository's config of a linked worktree lie outside ROOT and still come from the repo.
        output = (
            "file:D:/elsewhere/included.cfg\0core.sshcommand\nssh -i key\0"
            "file:D:/main-repo/.git/config\0credential.helper\nx\0"
            "command line:\0credential.helper\nx\0"
        )
        self.assertEqual(release.repository_config_problems(output, release.ROOT), [])
        problems = release.repository_config_problems(output, release.ROOT, local=True)
        self.assertEqual(
            problems,
            ["core.sshcommand is set in D:/elsewhere/included.cfg", "credential.helper is set in D:/main-repo/.git/config"],
        )

    def test_check_push_config_asks_the_local_config_with_includes(self):
        calls = []

        def fake_git_run(*args, allowed=(0,), network=False):
            calls.append(args)
            if "--local" in args:
                return mock.Mock(returncode=0, stdout="file:D:/elsewhere/x.cfg\0core.askpass\nx\0")
            return mock.Mock(returncode=1, stdout="")

        with mock.patch.object(release, "git_run", fake_git_run):
            message = quiet_fail(self, release.check_push_config, self.HOST, self.URL)
        self.assertIn("core.askpass", message)
        self.assertIn(("config", "--local", "--includes", "--show-origin", "-z", "--get-regexp", release.CREDENTIAL_KEYS), calls)

    def test_failed_push_names_the_way_back(self):
        failed = mock.Mock(returncode=1, stdout="", stderr="rejected")
        with mock.patch.object(release, "git_run", return_value=failed), contextlib.redirect_stdout(io.StringIO()):
            message = quiet_fail(self, release.push, self.URL, COMMIT, "v0.1.0", "Forgejo", " hint: git tag -d v0.1.0")
        self.assertIn("rejected", message)
        self.assertIn("git tag -d v0.1.0", message)

    def test_github_hint_keeps_the_forgejo_flags(self):
        self.assertEqual(
            release.github_publish_hint("0.1.0", False, True),
            "py -3 tools/release.py --publish github --release 0.1.0 --prerelease --allow-unsigned",
        )
        self.assertEqual(
            release.github_publish_hint("0.2.0", True, False), "py -3 tools/release.py --publish github --release 0.2.0"
        )

    def test_push_output_must_name_the_expected_url(self):
        done = "\t%s:refs/heads/main\t[new branch]\nDone\n" % COMMIT
        self.assertIsNone(release.porcelain_destination_problem("To %s\n%s" % (self.URL, done), self.URL))
        anonymous = "To ssh://forge.example.invalid:2222/owner/repo.git\n" + done
        self.assertIsNone(release.porcelain_destination_problem(anonymous, self.URL))
        self.assertIsNone(
            release.porcelain_destination_problem("To github.com:o/r.git\n" + done, "git@github.com:o/r.git")
        )
        self.assertIn("another URL", release.porcelain_destination_problem("To ssh://evil.invalid/o/r\n" + done, self.URL))
        self.assertIn("no destination", release.porcelain_destination_problem(done, self.URL))


class FakeResponse(io.BytesIO):
    def __init__(self, status, payload):
        super().__init__(payload)
        self.status = status


class FakeOpener:
    """Records every request and answers from a list of (status, JSON) pairs."""

    def __init__(self, *answers):
        self.answers = list(answers)
        self.requests = []

    def open(self, request, timeout=None):
        self.requests.append(request)
        status, body = self.answers.pop(0)
        payload = json.dumps(body).encode("utf-8")
        if status >= 400:
            raise urllib.error.HTTPError(request.full_url, status, "error", {}, io.BytesIO(payload))
        return FakeResponse(status, payload)


def client(opener):
    return release.ForgejoClient("https://forge.example.invalid/", FAKE_TOKEN, "owner", "repo", opener)


class ForgejoClientTest(unittest.TestCase):
    def test_https_only(self):
        for url in ("http://forge.example.invalid", "forge.example.invalid", "https://u:p@forge.example.invalid", ""):
            with self.subTest(url=url), self.assertRaises(release.ForgejoError):
                release.ForgejoClient(url, FAKE_TOKEN, "o", "r", FakeOpener())
        self.assertEqual(release.api_base("https://forge.example.invalid/sub/"), "https://forge.example.invalid/sub/api/v1")

    def test_bad_token_is_refused_without_echo(self):
        with self.assertRaises(release.ForgejoError) as caught:
            release.ForgejoClient("https://forge.example.invalid", "fake token\n", "o", "r", FakeOpener())
        self.assertNotIn("fake token", str(caught.exception))

    def test_create_release_body_and_headers(self):
        opener = FakeOpener((201, {"id": 7}))
        body = release.release_request_body("v0.1.0", "Hangar Note 0.1.0-14", "- Notes", True, COMMIT)
        self.assertEqual(client(opener).create_release(body), {"id": 7})
        request = opener.requests[0]
        self.assertEqual(request.get_method(), "POST")
        self.assertEqual(request.full_url, "https://forge.example.invalid/api/v1/repos/owner/repo/releases")
        self.assertEqual(request.get_header("Authorization"), "token " + FAKE_TOKEN)
        # Unredirected: urllib never copies it to a redirect target.
        self.assertIn("Authorization", request.unredirected_hdrs)
        self.assertEqual(request.get_header("Content-type"), "application/json")
        self.assertEqual(
            json.loads(request.data),
            {
                "tag_name": "v0.1.0",
                "target_commitish": COMMIT,
                "name": "Hangar Note 0.1.0-14",
                "body": "- Notes",
                "draft": True,
                "prerelease": True,
            },
        )

    def test_missing_release_is_none(self):
        opener = FakeOpener((404, {"message": "not found"}))
        self.assertIsNone(client(opener).release_by_tag("v0.1.0"))
        self.assertTrue(opener.requests[0].full_url.endswith("/repos/owner/repo/releases/tags/v0.1.0"))

    def test_errors_never_contain_the_token(self):
        opener = FakeOpener((500, {"message": "bad token %s" % FAKE_TOKEN}))
        with self.assertRaises(release.ForgejoError) as caught:
            client(opener).repository()
        self.assertIn("500", str(caught.exception))
        self.assertNotIn(FAKE_TOKEN, str(caught.exception))

    def test_network_errors_never_contain_the_token(self):
        class Broken:
            def open(self, request, timeout=None):
                raise urllib.error.URLError("refused " + FAKE_TOKEN)

        with self.assertRaises(release.ForgejoError) as caught:
            client(Broken()).repository()
        self.assertNotIn(FAKE_TOKEN, str(caught.exception))

    def test_redirects_are_refused(self):
        handler = release._NoRedirect()
        request = urllib.request.Request("https://forge.example.invalid/api/v1/x")
        self.assertIsNone(handler.redirect_request(request, None, 302, "Found", {}, "https://other.invalid/"))
        opener = FakeOpener((302, {}))
        with self.assertRaises(release.ForgejoError):
            client(opener).repository()

    def test_upload_asset_multipart(self):
        opener = FakeOpener((201, {"id": 1, "size": len(b"installer bytes")}))
        client(opener).upload_asset(7, "Hangar-Note_0.1.0-14_x64-setup.exe", b"installer bytes")
        request = opener.requests[0]
        self.assertTrue(
            request.full_url.endswith("/repos/owner/repo/releases/7/assets?name=Hangar-Note_0.1.0-14_x64-setup.exe")
        )
        content_type = request.get_header("Content-type")
        self.assertTrue(content_type.startswith("multipart/form-data; boundary="))
        boundary = content_type.split("boundary=")[1].encode()
        self.assertTrue(request.data.startswith(b"--" + boundary + b"\r\n"))
        self.assertIn(b'name="attachment"; filename="Hangar-Note_0.1.0-14_x64-setup.exe"', request.data)
        self.assertIn(b"\r\n\r\ninstaller bytes\r\n--" + boundary + b"--\r\n", request.data)

    def test_upload_with_wrong_size_fails(self):
        with self.assertRaises(release.ForgejoError):
            client(FakeOpener((201, {"size": 2}))).upload_asset(7, "SHA256SUMS.txt", b"abc")

    def test_protocol_errors_are_forgejo_errors(self):
        class Broken:
            def open(self, request, timeout=None):
                raise release.http.client.RemoteDisconnected("closed " + FAKE_TOKEN)

        with self.assertRaises(release.ForgejoError) as caught:
            client(Broken()).repository()
        self.assertNotIn(FAKE_TOKEN, str(caught.exception))

    def test_push_permission(self):
        self.assertIsNone(release.repository_push_problem({"permissions": {"push": True}}))
        for answer in ({"permissions": {"push": False}}, {"permissions": {}}, {}, None):
            with self.subTest(answer=answer):
                self.assertIn("push permission", release.repository_push_problem(answer))

    def test_publish_clears_the_draft(self):
        opener = FakeOpener((200, {"id": 7, "draft": False}))
        client(opener).publish_release(7)
        self.assertEqual(opener.requests[0].get_method(), "PATCH")
        self.assertEqual(json.loads(opener.requests[0].data), {"draft": False})

    def test_multipart_refuses_paths(self):
        with self.assertRaises(ValueError):
            release.multipart_body("attachment", "../x.exe", b"")


class VersionRulesTest(unittest.TestCase):
    def setUp(self):
        self.empty = fresh_folder("release-empty")

    def test_build_number_without_base(self):
        self.assertEqual(release.build_number_from({"version": "0.1.0"}, 14), 14)
        self.assertEqual(release.build_number_from({"buildNumberBase": 84}, 14), 98)

    def test_display_and_names(self):
        self.assertEqual(release.display("0.1.0+14"), "0.1.0-14")
        self.assertEqual(release.tag_name("0.1.0+14"), "v0.1.0-14")
        self.assertEqual(release.legacy_tag_name("0.1.0"), "v0.1.0")
        self.assertEqual(release.installer_name("0.1.0+14"), "Hangar-Note_0.1.0-14_x64-setup.exe")
        self.assertEqual(release.parse_version("0.1.0+14"), ((0, 1, 0), 14))
        self.assertEqual(release.parse_version("0.1.0"), ((0, 1, 0), None))
        self.assertIsNone(release.parse_version("0.1.0-14"))

    def test_first_release(self):
        entries = [{"version": "0.1.0", "date": None, "items": []}]
        self.assertIsNone(release.release_problem("0.1.0", "0.1.0", entries, self.empty))

    def test_release_must_be_the_top_changelog_entry(self):
        entries = [{"version": "0.2.0", "date": None}, {"version": "0.1.0", "date": "2026-11-27"}]
        self.assertIn("highest", release.release_problem("0.1.0", "0.2.0", entries, self.empty))
        self.assertIn("X.Y.Z", release.release_problem("0.2.0+3", "0.2.0", entries, self.empty))

    def test_release_not_lower_than_files_nor_released(self):
        entries = [{"version": "0.1.0", "date": "2026-11-27"}]
        self.assertIn("higher than the released", release.release_problem("0.1.0", "0.1.0+14", entries, self.empty))
        entries = [{"version": "0.1.0", "date": None}]
        self.assertIn("lower", release.release_problem("0.1.0", "0.2.0", entries, self.empty))

    def test_existing_release_folder_blocks_a_rebuild(self):
        folder = fresh_folder("release-existing")
        (folder / "0.1.0-14").mkdir()
        entries = [{"version": "0.1.0", "date": None}]
        self.assertIn("exists already", release.release_problem("0.1.0", "0.1.0", entries, folder))

    def test_next(self):
        released = [{"version": "0.1.0", "date": "2026-11-27"}]
        self.assertIsNone(release.next_problem("0.2.0", "0.1.0+14", released, self.empty))
        self.assertIn("not released", release.next_problem("0.2.0", "0.1.0", [{"version": "0.1.0", "date": None}], self.empty))
        self.assertIn("higher", release.next_problem("0.1.0", "0.1.0+14", released, self.empty))
        self.assertEqual(release.with_next_entry(released, "0.2.0")[0], {"version": "0.2.0", "date": None, "items": []})
        self.assertEqual(release.suggest_next("0.1.3"), "0.2.0")

    def test_release_commit(self):
        files = ["package.json", "src/changelog.json", "src-tauri/Cargo.lock"]
        self.assertIsNone(release.release_commit_problem(15, 14, files))
        self.assertIn("commit 15", release.release_commit_problem(16, 14, files))
        self.assertIn("src/main.tsx", release.release_commit_problem(15, 14, files + ["src/main.tsx"]))

    def test_version_replacements_keep_the_format(self):
        package = '{\n  "name": "hangar-note",\n  "version": "0.1.0",\n  "list": [1, 2]\n}\n'
        self.assertEqual(
            release.replace_json_version(package, "0.1.0+14"),
            '{\n  "name": "hangar-note",\n  "version": "0.1.0+14",\n  "list": [1, 2]\n}\n',
        )
        self.assertIsNone(release.replace_json_version('{\n"version": "0.1.0"\n}', "0.2.0"))
        cargo = '[package]\nname = "hangar-note"\nversion = "0.1.0"\n\n[dependencies]\nx = { version = "1" }\n'
        self.assertIn('version = "0.1.0+14"', release.replace_cargo_version(cargo, "0.1.0+14"))
        self.assertIn('version = "1"', release.replace_cargo_version(cargo, "0.1.0+14"))
        lock = '[[package]]\nname = "other"\nversion = "1.0.0"\n\n[[package]]\nname = "hangar-note"\nversion = "0.1.0"\n'
        updated = release.replace_lock_version(lock, "0.1.0+14")
        self.assertIn('name = "other"\nversion = "1.0.0"', updated)
        self.assertIn('name = "hangar-note"\nversion = "0.1.0+14"', updated)
        # The core crate next to the app (`crates/hangar-note-core`) keeps its own fixed version.
        lock = '[[package]]\nname = "hangar-note"\nversion = "0.1.0"\n\n[[package]]\nname = "hangar-note-core"\nversion = "0.0.0"\n'
        updated = release.replace_lock_version(lock, "0.1.0+14")
        self.assertIn('name = "hangar-note"\nversion = "0.1.0+14"', updated)
        self.assertIn('name = "hangar-note-core"\nversion = "0.0.0"', updated)
        lock = '[[package]]\nname = "hangar-note-core"\nversion = "0.0.0"\n'
        self.assertIsNone(release.replace_lock_version(lock, "0.1.0+14"))

    def test_the_real_files_carry_a_replaceable_version(self):
        for path, replace in (
            (release.TAURI_CONF, release.replace_json_version),
            (release.PACKAGE_JSON, release.replace_json_version),
            (release.CARGO_TOML, release.replace_cargo_version),
            (release.CARGO_LOCK, release.replace_lock_version),
        ):
            with self.subTest(path=path.name):
                self.assertIsNotNone(replace(path.read_text(encoding="utf-8"), "9.9.9+1"))

    def test_notes_are_the_english_items(self):
        entry = {"version": "0.1.0", "items": [{"en": " One. ", "de": "Eins."}, {"en": "Two."}]}
        self.assertEqual(release.changelog_notes(entry), "- One.\n- Two.")
        self.assertIsNone(release.changelog_notes({"version": "0.2.0", "items": []}))


class ReleaseTagTest(unittest.TestCase):
    """The tag carries the build number; releases published before that keep their vX.Y.Z tag."""

    def tags(self, *local):
        def fake_git(*args):
            self.assertEqual(args[:2], ("tag", "--list"))
            return "\n".join(local)

        return mock.patch.multiple(
            release, git=fake_git, local_tag_commit=lambda tag: COMMIT if tag in local else None
        )

    def test_a_new_release_is_tagged_with_its_build_number(self):
        with self.tags():
            self.assertEqual(release.release_tag("0.13.0+400"), "v0.13.0-400")

    def test_an_older_release_keeps_its_tag(self):
        with self.tags("v0.12.0"):
            self.assertEqual(release.release_tag("0.12.0+372"), "v0.12.0")

    def test_the_tag_with_the_build_number_wins(self):
        with self.tags("v0.13.0-400"):
            self.assertEqual(release.release_tag("0.13.0+400"), "v0.13.0-400")

    def test_every_tag_of_a_version_counts_and_no_other(self):
        with self.tags("v0.1.0", "v0.1.0-14", "v0.1.0-rc1", "v0.1.01", "v0.1.0-14-x"):
            self.assertEqual(release.version_tags("0.1.0"), ["v0.1.0", "v0.1.0-14"])

    def test_the_server_is_asked_for_both_forms(self):
        calls = []

        def fake_git_run(*args, allowed=(0,), network=False):
            calls.append((args, network))
            return mock.Mock(stdout="%s\trefs/tags/v0.1.0-14\n%s\trefs/tags/v0.1.0-rc1\n" % (COMMIT, COMMIT))

        with mock.patch.object(release, "git_run", fake_git_run):
            self.assertEqual(release.remote_version_tags("push-url", "0.1.0"), ["v0.1.0-14"])
        self.assertEqual(calls, [(("ls-remote", "--tags", "push-url", "refs/tags/v0.1.0", "refs/tags/v0.1.0-*"), True)])


class ReadmeImageVersionTest(unittest.TestCase):
    """The README images carry the version they were rendered with; a build of another one stops."""

    # Signature, IHDR and IEND are all the reader and the writer look at.
    PNG = (
        b"\x89PNG\r\n\x1a\n"
        + struct.pack(">I4s13sI", 13, b"IHDR", b"\0" * 13, 0)
        + struct.pack(">I4sI", 0, b"IEND", 0xAE426082)
    )

    def setUp(self):
        self.folder = fresh_folder("readme-images")

    def image(self, name, shown):
        data = self.PNG
        if shown is not None:
            text = release.IMAGE_VERSION_KEY + b"\0" + shown.encode("ascii")
            data = data[:-12] + struct.pack(">I4s", len(text), b"tEXt") + text + b"\0\0\0\0" + data[-12:]
        (self.folder / name).write_bytes(data)

    def test_images_of_the_build_pass(self):
        self.image("a.png", "0.13.0-400")
        self.image("own.png", None)
        self.assertIsNone(release.readme_image_problem(self.folder, "0.13.0+400"))

    def test_another_build_number_is_named(self):
        self.image("a.png", "0.13.0-400")
        self.image("b.png", "0.13.0-399")
        problem = release.readme_image_problem(self.folder, "0.13.0+400")
        self.assertIn("b.png (0.13.0-399)", problem)
        self.assertNotIn("a.png", problem)
        self.assertIn("pnpm readme:shots", problem)

    def test_an_image_left_over_from_an_older_release_stops(self):
        self.image("hangar-note-dark.png", "0.13.0-400")
        self.image("hangar-note-old-dark.png", None)
        problem = release.readme_image_problem(self.folder, "0.13.0+400")
        self.assertIn("hangar-note-old-dark.png (no version)", problem)
        self.assertNotIn("hangar-note-dark.png", problem)

    def test_images_without_any_version_stop(self):
        self.image("old.png", None)
        self.assertIn("pnpm readme:shots", release.readme_image_problem(self.folder, "0.13.0+400"))

    def test_reads_what_the_screenshot_tool_writes(self):
        source = self.folder / "plain.png"
        source.write_bytes(self.PNG)
        script = (
            "import { readFileSync, writeFileSync } from 'node:fs';"
            "const { stampVersion } = await import(process.argv[1]);"
            "writeFileSync(process.argv[3], stampVersion(readFileSync(process.argv[2]), '0.13.0-400'));"
        )
        subprocess.run(
            [shutil.which("node"), "--input-type=module", "-e", script,
             (release.ROOT / "tools" / "readme-shots" / "png.mjs").as_uri(), str(source), str(self.folder / "a.png")],
            check=True,
        )
        self.assertEqual(release.image_version((self.folder / "a.png").read_bytes()), "0.13.0-400")


class ChecksumTest(unittest.TestCase):
    def setUp(self):
        self.root = fresh_folder("checksums")
        self.folder = self.root / "0.1.0-14"
        self.folder.mkdir()
        self.name = "Hangar-Note_0.1.0-14_x64-setup.exe"
        (self.folder / self.name).write_bytes(b"abc")

    def read(self):
        return release.read_release_files(self.folder, self.name, self.root)

    def test_sha256sum_format_with_lf(self):
        release.write_checksums(self.folder, [self.name])
        line = b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  " + self.name.encode() + b"\n"
        self.assertEqual((self.folder / "SHA256SUMS.txt").read_bytes(), line)
        assets, problems = self.read()
        self.assertEqual(problems, [])
        self.assertEqual([(asset.name, asset.data) for asset in assets], [(self.name, b"abc"), ("SHA256SUMS.txt", line)])

    def test_changed_file_is_detected(self):
        release.write_checksums(self.folder, [self.name])
        (self.folder / self.name).write_bytes(b"abd")
        _, problems = self.read()
        self.assertTrue(any("does not match" in problem for problem in problems))

    def test_listed_names_must_be_exactly_the_installer(self):
        (self.folder / "extra.txt").write_bytes(b"x")
        release.write_checksums(self.folder, [self.name, "extra.txt"])
        _, problems = self.read()
        self.assertTrue(any("exactly" in problem for problem in problems))
        (self.folder / "SHA256SUMS.txt").write_bytes(("0" * 64 + "  ../evil.txt\n").encode())
        _, problems = self.read()
        self.assertTrue(any("unreadable line" in problem for problem in problems))

    def test_folder_must_lie_inside_release(self):
        release.write_checksums(self.folder, [self.name])
        other = fresh_folder("checksums-other")
        _, problems = release.read_release_files(self.folder, self.name, other)
        self.assertTrue(any("not inside" in problem for problem in problems))

    def test_links_and_reparse_points_are_refused(self):
        regular = release.os.lstat(self.folder / self.name)
        self.assertIsNone(release.plain_stat_problem(regular))
        self.assertIn("regular", release.plain_stat_problem(release.os.lstat(self.folder)))
        self.assertIsNone(release.plain_stat_problem(release.os.lstat(self.folder), directory=True))
        fake = mock.Mock(st_mode=regular.st_mode, st_file_attributes=release.FILE_ATTRIBUTE_REPARSE_POINT)
        self.assertIn("reparse", release.plain_stat_problem(fake))

    def test_a_symlinked_installer_is_refused(self):
        outside = fresh_folder("checksums-outside") / "real.exe"
        outside.write_bytes(b"abc")
        link = self.folder / self.name
        link.unlink()
        try:
            link.symlink_to(outside)
        except OSError:
            self.skipTest("creating symbolic links needs a privilege here")
        release.write_checksums(self.folder, [self.name])
        _, problems = self.read()
        self.assertTrue(any("link" in problem for problem in problems))

    def test_build_commit(self):
        self.assertIsNone(release.read_build_commit(self.folder))
        (self.folder / "BUILD_COMMIT").write_bytes((COMMIT + "\n").encode())
        self.assertEqual(release.read_build_commit(self.folder), COMMIT)
        rel = release.Release("0.1.0", "0.1.0+14", self.folder)
        self.assertIsNone(release.build_commit_problem(rel, COMMIT))
        self.assertIn("does not follow", release.build_commit_problem(rel, "f" * 40))
        (self.folder / "BUILD_COMMIT").write_bytes(b"HEAD\n")
        self.assertIn("missing", release.build_commit_problem(rel, COMMIT))

    def test_recheck_catches_a_swap(self):
        release.write_checksums(self.folder, [self.name])
        assets, _ = self.read()
        rel = release.Release("0.1.0", "0.1.0+14", self.folder)
        release.recheck(rel, assets, "now")
        (self.folder / self.name).write_bytes(b"abd")
        self.assertIn("changed now", quiet_fail(self, release.recheck, rel, assets, "now"))


class GithubCommandsTest(unittest.TestCase):
    FILES = [Path("release/0.1.0-14/Hangar-Note_0.1.0-14_x64-setup.exe"), Path("release/0.1.0-14/SHA256SUMS.txt")]

    def commands(self, prerelease=False, draft=False):
        return release.github_release_commands(
            "C:/gh/gh.exe", "v0.1.0", "owner/hangar-note", self.FILES, "Hangar Note 0.1.0-14", prerelease, draft,
        )

    def test_draft_first_then_published(self):
        create, edit = self.commands()
        self.assertEqual(create[:4], ["C:/gh/gh.exe", "release", "create", "v0.1.0"])
        self.assertEqual(create[4:6], [str(path) for path in self.FILES])
        for flag in ("--verify-tag", "--draft"):
            self.assertIn(flag, create)
        self.assertEqual(create[create.index("--repo") + 1], "owner/hangar-note")
        self.assertEqual(create[create.index("--title") + 1], "Hangar Note 0.1.0-14")
        self.assertEqual(edit, ["C:/gh/gh.exe", "release", "edit", "v0.1.0", "--repo", "owner/hangar-note", "--draft=false", "--latest"])
        # The notes come through standard input, never as a file in the (shared) release folder.
        self.assertEqual(create[create.index("--notes-file") + 1], "-")
        self.assertTrue(all(isinstance(arg, str) for argv in (create, edit) for arg in argv))

    def test_prerelease_is_never_latest(self):
        create, edit = self.commands(prerelease=True)
        self.assertIn("--prerelease", create)
        self.assertNotIn("--latest", edit)

    def test_draft_stays_a_draft(self):
        self.assertEqual(len(self.commands(draft=True)), 1)

    def test_gh_gets_the_notes_on_standard_input(self):
        seen = []

        def run(argv, **kwargs):
            seen.append(kwargs)
            return release.subprocess.CompletedProcess(argv, 0, "", "")

        with mock.patch.object(release.subprocess, "run", run):
            release.gh_run(["gh.exe", "release", "create"], input_text="- First release.\n")
            release.gh_run(["gh.exe", "release", "view"])
        self.assertEqual(seen[0]["input"], "- First release.\n")
        self.assertNotIn("stdin", seen[0])
        self.assertEqual(seen[1]["stdin"], release.subprocess.DEVNULL)
        self.assertNotIn("input", seen[1])


class ReleaseDirTest(unittest.TestCase):
    """HANGAR_NOTE_RELEASE_DIR: required, absolute, a plain folder outside the repository."""

    def setUp(self):
        base = fresh_folder("release-dir")
        self.root = base / "repo"
        self.outside = base / "releases"
        self.root.mkdir()
        self.outside.mkdir()

    def find(self, environ=None, dotenv=None):
        return release.release_dir(environ or {}, dotenv or {}, self.root)

    def refused(self, environ=None, dotenv=None):
        with self.assertRaises(release.ReleaseDirError) as caught:
            self.find(environ, dotenv)
        return str(caught.exception)

    def test_missing_variable_is_refused_with_a_hint(self):
        message = self.refused()
        self.assertIn("HANGAR_NOTE_RELEASE_DIR is not set", message)
        self.assertIn(".env", message)
        self.assertIn("HANGAR_NOTE_RELEASE_DIR", self.refused({"HANGAR_NOTE_RELEASE_DIR": "  "}, {}))

    def test_environment_wins_over_dotenv(self):
        other = fresh_folder("release-dir-other")
        found = self.find({"HANGAR_NOTE_RELEASE_DIR": str(self.outside)}, {"HANGAR_NOTE_RELEASE_DIR": str(other)})
        self.assertEqual(found, self.outside)
        self.assertEqual(self.find({}, {"HANGAR_NOTE_RELEASE_DIR": str(other)}), other)

    def test_relative_path_is_refused(self):
        self.assertIn("absolute", self.refused({"HANGAR_NOTE_RELEASE_DIR": "releases"}))
        self.assertIn("absolute", self.refused({}, {"HANGAR_NOTE_RELEASE_DIR": "../releases"}))

    def test_path_inside_the_repository_is_refused(self):
        for inside in (self.root, self.root / "release", self.outside / ".." / "repo" / "release"):
            self.assertIn("outside the repository", self.refused({"HANGAR_NOTE_RELEASE_DIR": str(inside)}))

    def test_valid_folder_is_used(self):
        self.assertEqual(self.find({"HANGAR_NOTE_RELEASE_DIR": str(self.outside)}), self.outside)

    def test_missing_folder_below_an_existing_one_is_accepted_but_not_created(self):
        missing = self.outside / "hangar-note"
        self.assertEqual(self.find({"HANGAR_NOTE_RELEASE_DIR": str(missing)}), missing)
        self.assertFalse(missing.exists())

    def test_file_is_refused(self):
        plain = self.outside / "file"
        plain.write_text("x", encoding="utf-8")
        self.assertIn("is not a folder", self.refused({"HANGAR_NOTE_RELEASE_DIR": str(plain)}))
        self.assertIn("cannot be created", self.refused({"HANGAR_NOTE_RELEASE_DIR": str(plain / "below")}))

    @unittest.skipUnless(release.os.name == "nt", "junctions are a Windows feature")
    def test_junction_is_refused(self):
        import _winapi

        elsewhere = self.outside / "junction-to-elsewhere"
        _winapi.CreateJunction(str(fresh_folder("release-dir-target")), str(elsewhere))
        self.addCleanup(release.os.rmdir, elsewhere)
        self.assertIn("link or reparse point", self.refused({"HANGAR_NOTE_RELEASE_DIR": str(elsewhere)}))
        into_repo = self.outside / "junction-to-repo"
        _winapi.CreateJunction(str(self.root), str(into_repo))
        self.addCleanup(release.os.rmdir, into_repo)
        self.assertIn("outside the repository", self.refused({"HANGAR_NOTE_RELEASE_DIR": str(into_repo / "out")}))

    @unittest.skipUnless(release.os.name == "nt", "junctions are a Windows feature")
    def test_collect_refuses_a_release_folder_swapped_for_a_junction_during_the_build(self):
        import _winapi

        elsewhere = fresh_folder("release-dir-swapped-target")
        swapped = self.outside / "swapped"
        _winapi.CreateJunction(str(elsewhere), str(swapped))
        self.addCleanup(release.os.rmdir, swapped)
        setup = self.outside / "setup.exe"
        setup.write_bytes(b"installer")
        with mock.patch.object(release, "RELEASE_DIR", swapped):
            message = quiet_fail(
                self, release.collect, setup, release.sha256_hex(setup), "9.9.0+1", "0" * 40, "sig", {}
            )
        self.assertIn("link or reparse point", message)
        self.assertEqual(list(elsewhere.iterdir()), [])

    def test_every_mode_needs_it_even_a_dry_run(self):
        missing_env = fresh_folder("release-dir-env") / ".env"
        for argv in (["--next", "9.9.0", "--dry-run"], ["--version", "9.9.0", "--dry-run"], ["--publish", "forgejo"]):
            with mock.patch.object(release.sys, "argv", ["release.py", *argv]), mock.patch.object(
                release, "DOTENV", missing_env
            ), mock.patch.dict(release.os.environ, {"PATH": "p"}, clear=True):
                self.assertIn("HANGAR_NOTE_RELEASE_DIR is not set", quiet_fail(self, release.main))
            self.assertIsNone(release.RELEASE_DIR)


def report(status="Valid", signer="Microsoft Corporation"):
    return json.dumps({"Status": status, "Timestamped": True, "Signer": signer})


class WebviewBootstrapperTest(unittest.TestCase):
    """The setup the bundler embeds comes from its cache, which it never checks."""

    def build(self, after=None, verdict=report()):
        """Runs release.build over a made-up cache with an old file in it; `after` is what the
        bundler leaves there. Returns the file and whether the old one was still there."""
        cache = fresh_folder("webview2-cache")
        file = release.webview2_bootstrapper(cache)
        file.parent.mkdir(parents=True)
        file.write_bytes(b"old")
        neighbor = file.parent / "other.exe"
        neighbor.write_bytes(b"kept")
        seen = {}

        def fake_run(command, cwd, env, check):
            seen["old"] = file.exists()
            if after is not None:
                file.write_bytes(after)
            return mock.Mock(returncode=0)

        def fake_check(path, signer=None):
            seen["checked"] = (path, signer)
            return release.signature_problem(verdict, signer)

        with mock.patch.object(release, "tauri_command", return_value=["node"]), mock.patch.object(
            release.subprocess, "run", fake_run
        ), mock.patch.object(release, "webview2_bootstrapper", return_value=file), mock.patch.object(
            release, "authenticode_problem", fake_check
        ):
            release.build(None, cache / "frontend")
        self.assertEqual(neighbor.read_bytes(), b"kept")
        return file, seen

    def test_the_file_is_where_the_bundler_keeps_it(self):
        self.assertEqual(
            release.webview2_bootstrapper(Path("cache")), Path("cache/tauri/MicrosoftEdgeWebview2Setup.exe")
        )
        conf = json.loads(release.TAURI_CONF.read_text(encoding="utf-8"))
        # With it the bundler would keep its tools under target/.tauri instead.
        self.assertNotIn("useLocalToolsDir", conf["bundle"])

    def test_the_old_file_is_gone_before_the_build_and_the_new_one_checked(self):
        file, seen = self.build(after=b"new")
        self.assertFalse(seen["old"])
        self.assertEqual(seen["checked"], (file, "Microsoft Corporation"))

    def test_another_signer_an_unsigned_or_a_missing_file_abort(self):
        for after, verdict, reason in (
            (b"new", report(signer="Somebody Else"), "Somebody Else"),
            (b"new", report(status="NotSigned", signer=None), "NotSigned"),
            (None, report(), "missing"),
        ):
            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr), self.assertRaises(SystemExit):
                self.build(after=after, verdict=verdict)
            self.assertIn(reason, stderr.getvalue())

    def test_the_check_asks_powershell_for_the_signer_and_hands_the_path_in_the_environment(self):
        self.assertIn("Signer", release.VERIFY_SCRIPT)
        self.assertIn("$env:HANGAR_NOTE_VERIFY_PATH", release.VERIFY_SCRIPT)


class BuildTest(unittest.TestCase):
    def test_signing_config_stays_out_of_the_release_folder_and_the_build_sees_no_secret(self):
        folder = fresh_folder("build-signing-config")
        releases = fresh_folder("build-releases")
        seen = {}

        def fake_run(command, cwd, env, check):
            config = Path(command[command.index("--config") + 1])
            seen.update(config=config, data=json.loads(config.read_text(encoding="utf-8")), env=env)
            return mock.Mock(returncode=0)

        signing = {"bundle": {"windows": {"certificateThumbprint": THUMB.upper()}}}
        environ = {"PATH": "p", "HANGAR_NOTE_CERT_THUMBPRINT": THUMB, "FORGEJO_TOKEN": FAKE_TOKEN}
        with mock.patch.object(release, "tauri_command", return_value=["node", "tauri.js", "build"]), mock.patch.object(
            release.subprocess, "run", fake_run
        ), mock.patch.object(release, "SIGNING_CONFIG_DIR", folder), mock.patch.object(
            release, "webview2_bootstrapper", return_value=mock.Mock(is_file=lambda: True)
        ), mock.patch.object(release, "authenticode_problem", return_value=None), mock.patch.object(
            release, "RELEASE_DIR", releases
        ), mock.patch.dict(release.os.environ, environ, clear=True):
            release.build(signing, releases / "frontend")
        self.assertTrue(release.is_inside(seen["config"], folder))
        self.assertEqual(list(releases.iterdir()), [])
        self.assertFalse(seen["config"].exists())
        dist = seen["data"].pop("build")["frontendDist"]
        self.assertEqual((release.TAURI_CONF.parent / dist).resolve(), (releases / "frontend").resolve())
        self.assertFalse(Path(dist).is_absolute())
        self.assertEqual(seen["data"], signing)
        self.assertEqual(seen["env"], {"PATH": "p", "HANGAR_NOTE_FRONTEND_DIR": str(releases / "frontend")})


class FrontendTest(unittest.TestCase):
    """0.12.0 shipped with dist/index.html renamed by a sync client and showed an empty window."""

    PAGE = '<script type="module" src="/assets/index-a1.js"></script><link href="/assets/index-b2.css">'

    def built(self, names, embedded=None):
        folder = fresh_folder("frontend")
        self.addCleanup(shutil.rmtree, folder, True)
        for name in names:
            path = folder / "dist" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(self.PAGE if name.endswith(".html") else "x", encoding="utf-8")
        program = folder / "app.exe"
        keys = names if embedded is None else embedded
        program.write_bytes(b"MZ" + b"\0".join(("/" + name).encode() for name in keys))
        return release.frontend_problem(folder / "dist", program)

    FILES = ["index.html", "assets/index-a1.js", "assets/index-b2.css", "assets/lazy-c3.js"]

    def test_a_complete_frontend_passes(self):
        self.assertIsNone(self.built(self.FILES))

    def test_files_a_sync_client_renamed_stop_the_release(self):
        copy = " (conflict PC 2026-12-25 2)"
        self.assertIn("renamed", self.built(["index%s.html" % copy, *self.FILES[1:]]))
        self.assertIn("renamed", self.built([name.replace("assets", "assets" + copy) for name in self.FILES]))

    def test_a_missing_file_stops_the_release(self):
        self.assertIn("no index.html", self.built(self.FILES[1:]))
        self.assertIn("index-b2.css", self.built([self.FILES[0], self.FILES[1], self.FILES[3]]))
        self.assertIn("lazy-c3.js", self.built(self.FILES, embedded=self.FILES[:3]))

    def test_every_build_gets_its_own_folder_beside_the_releases(self):
        root = fresh_folder("frontend-root")
        self.addCleanup(shutil.rmtree, root, True)
        first, second = release.new_frontend_folder(root), release.new_frontend_folder(root)
        self.assertNotEqual(first, second)
        self.assertEqual(first.parent, root)
        self.assertEqual(release.release_folders(root), {})


class CmakeTest(unittest.TestCase):
    def test_visual_studios_cmake_is_found_without_one_on_path(self):
        folder = TMP / "cmake"
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        self.addCleanup(shutil.rmtree, folder, True)
        with mock.patch.object(release, "find_tool", return_value=None):
            self.assertIsNone(release.find_cmake({}, [str(folder)]))
            shipped = folder / "Microsoft Visual Studio/2022/BuildTools/Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe"
            shipped.parent.mkdir(parents=True)
            shipped.write_bytes(b"")
            self.assertEqual(release.find_cmake({}, [str(folder)]), str(shipped))
            # CMAKE names one; a path that is no file is not used.
            self.assertEqual(release.find_cmake({"CMAKE": str(shipped)}, []), str(shipped))
            self.assertIsNone(release.find_cmake({"CMAKE": str(folder / "no.exe")}, [str(folder)]))

    def test_the_build_names_it_and_stays_without_secrets(self):
        env = release.build_environment({"PATH": "p", "GH_TOKEN": "x"}, "c")
        self.assertEqual(env, {"PATH": "p", "CMAKE": "c"})


def fake_program(imports, delayed=()):
    """A minimal PE32+ file with one section that names `imports` and `delayed` as DLLs: only
    what an import table reader looks at."""
    base = 0x1000
    names = bytearray()

    def put(name):
        rva = base + 0x400 + len(names)
        names.extend(name.encode("ascii") + b"\0")
        return rva

    normal = b"".join(struct.pack("<IIIII", 1, 0, 0, put(name), 1) for name in imports) + bytes(20)
    delay = b"".join(struct.pack("<8I", 1, put(name), 0, 0, 0, 0, 0, 0) for name in delayed) + bytes(32)
    section = bytearray(0x800)
    section[: len(normal)] = normal
    section[0x200 : 0x200 + len(delay)] = delay
    section[0x400 : 0x400 + len(names)] = names
    optional = bytearray(240)
    struct.pack_into("<H", optional, 0, 0x20B)
    struct.pack_into("<II", optional, 112 + 8, base, len(normal))
    struct.pack_into("<II", optional, 112 + 8 * 13, base + 0x200, len(delay))
    header = bytearray(64)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 0x3C, 64)
    coff = b"PE\0\0" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, len(optional), 0x22)
    table = struct.pack("<8sIIIIIIHHI", b".idata", 0x800, base, 0x800, 0x200, 0, 0, 0, 0, 0)
    start = bytes(header) + coff + bytes(optional) + table
    return start + bytes(0x200 - len(start)) + bytes(section)


class RuntimeImportsTest(unittest.TestCase):
    def program(self, data):
        folder = fresh_folder("imports")
        self.addCleanup(shutil.rmtree, folder, True)
        path = folder / "app.exe"
        path.write_bytes(data)
        return path

    def test_the_import_tables_are_read(self):
        path = self.program(fake_program(["KERNEL32.dll", "MSVCP140.dll"], ["ole32.dll"]))
        self.assertEqual(release.imported_dlls(path), ["KERNEL32.dll", "MSVCP140.dll", "ole32.dll"])
        self.assertIsNone(release.runtime_problem(self.program(fake_program(["KERNEL32.dll"]))))

    def test_the_visual_cpp_runtime_stops_the_release(self):
        for name in ("MSVCP140.dll", "vcruntime140_1.dll", "MSVCP140D.dll"):
            problem = release.runtime_problem(self.program(fake_program(["KERNEL32.dll", name])))
            self.assertIn(name, problem)
        delayed = self.program(fake_program(["KERNEL32.dll"], ["VCRUNTIME140.dll"]))
        self.assertIn("VCRUNTIME140.dll", release.runtime_problem(delayed))
        self.assertIsNotNone(release.runtime_problem(self.program(b"no program")))


class BuildEnvironmentTest(unittest.TestCase):
    def test_nothing_from_outside_changes_how_whisper_is_built(self):
        environ = {
            "PATH": "p",
            "GGML_NATIVE": "ON",
            "WHISPER_CUBE": "1",
            "CMAKE_PROJECT_INCLUDE": "other",
            "cmake_generator": "Ninja",
            "RUSTFLAGS": "-C target-cpu=native",
            "CARGO_ENCODED_RUSTFLAGS": "x",
            "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS": "x",
            "CL": "/MD",
            "_CL_": "/MD",
            "cflags": "/MD",
            "CXXFLAGS": "/MD",
            "CFLAGS_x86_64_pc_windows_msvc": "/MD",
            "TARGET_CXXFLAGS": "/MD",
        }
        self.assertEqual(release.build_environment(environ, "c", "l"), {"PATH": "p", "CMAKE": "c", "LIBCLANG_PATH": "l"})

    def test_libclang_is_looked_for_before_anything_changes(self):
        folder = fresh_folder("llvm")
        self.addCleanup(shutil.rmtree, folder, True)
        with mock.patch.object(release, "find_tool", return_value=None):
            self.assertIsNone(release.find_libclang({"ProgramFiles": str(folder)}))
            shipped = folder / "LLVM" / "bin"
            shipped.mkdir(parents=True)
            (shipped / "libclang.dll").write_bytes(b"")
            self.assertEqual(release.find_libclang({"ProgramFiles": str(folder)}), str(shipped))
            self.assertIsNone(release.find_libclang({"LIBCLANG_PATH": str(folder)}))


class BuildInputsTest(unittest.TestCase):
    def test_hidden_build_inputs_are_found(self):
        root = fresh_folder("inputs")
        (root / "src-tauri").mkdir()
        (root / "src-tauri" / "tauri.conf.json").write_text("{}")
        (root / "src-tauri" / "tauri.windows.conf.json").write_text("{}")
        (root / ".cargo").mkdir()
        (root / ".cargo" / "config.toml").write_text("")
        (root / ".npmrc").write_text("")
        found = {path.relative_to(root).as_posix() for path in release.build_input_problems(root, ancestors=[])}
        self.assertEqual(found, {"src-tauri/tauri.windows.conf.json", ".cargo/config.toml", ".npmrc"})

    def test_clean_root_has_none(self):
        root = fresh_folder("inputs-clean")
        (root / "src-tauri").mkdir()
        self.assertEqual(release.build_input_problems(root, ancestors=[]), [])

    def test_filters_are_switched_off(self):
        self.assertEqual(
            release.filter_overrides("filter.lfs.clean\ngit-lfs clean\0"),
            ["-c", "filter.lfs.clean=", "-c", "filter.lfs.smudge=", "-c", "filter.lfs.process=", "-c", "filter.lfs.required=false"],
        )
        self.assertIsNone(release.filter_overrides("filter.a=b.clean\nx\0"))


class ProgramTest(unittest.TestCase):
    def test_programs_in_the_repository_never_count(self):
        root = fresh_folder("programs")
        inside = root / "repo" / "bin"
        outside = root / "system"
        inside.mkdir(parents=True)
        outside.mkdir()
        for folder in (inside, outside):
            (folder / "git.exe").write_bytes(b"")
            (folder / "git.cmd").write_bytes(b"")
        search = "relative;%s;%s" % (inside, outside)
        with mock.patch.object(release.os, "pathsep", ";"):
            found = release.find_program("git", search, [root / "repo"], True)
        self.assertEqual(Path(found), outside.resolve() / "git.exe")

    def test_tauri_cli_matches_the_lock_file(self):
        lock = "importers:\n  .:\n    devDependencies:\n      '@tauri-apps/cli':\n        specifier: ^2.12.4\n        version: 2.12.6\n"
        self.assertEqual(release.locked_cli_version(lock), "2.12.6")
        self.assertIsNone(release.cli_version_problem('{"version": "2.12.6"}', lock))
        self.assertIn("pnpm install", release.cli_version_problem('{"version": "2.12.5"}', lock))


# A throwaway key pair made for these tests only (`tauri signer generate` under tests/.tmp, then
# discarded): its public key and the signature of a dummy file for version 0.4.0+60. Never the
# release key.
THROWAWAY_PUBKEY = (
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQxQjQzRjJBNDQ5MzVCNDUKUldSRlc1TkVLaiswUVgz"
    "YXhkRU9qTjNhQnJDZkd2Q3JRakJJcWgyV05vTElyK2JOL0xaVUxqUUMK"
)
THROWAWAY_SIGNATURE = (
    "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSRlc1TkVLaiswUVJTUG5GOFph"
    "WDd2aDFFc3dibEdPVDAwb01UMXNzdGp5Tkhqa3dZS01HbUhwdGxYdHdBUTVrV2xvWnFuT3hxTkhUYlJzVWkzaUMyWXJDU0NI"
    "aDkzRFE0PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1OTYyNTcwCWZpbGU6ZHVtbXktc2V0dXAuZXhlCXZlcnNp"
    "b246MC40LjArNjAKTkU4RnY0S3RPa1RzWk9lbCtaRzV4bUVSV05sODdKd09JVVcrRjkvOEhjaktnOGRLdFN6eU9PQUVHS2tD"
    "azd3aE03VXozNGxkTmhqTDg3L29VOVBPQkE9PQo="
)
# The project's real public key (tauri.conf.json): a signature of the throwaway key fails against it.
PROJECT_PUBKEY_ID = "B50B4B4E032A9BB8"
FAKE_PASSWORD = "marker-password-9d2"


class FakeCredentialApi:
    """advapi32 as read_generic_credential uses it: CredReadW fills the pointer it is given."""

    def __init__(self, blob=None):
        self.blob = blob
        self.freed = []
        self.asked = []
        if blob is not None:
            self.buffer = (release.ctypes.c_ubyte * max(len(blob), 1)).from_buffer_copy(blob or b"\0")
            self.credential = release.CREDENTIALW()
            self.credential.Type = release.CRED_TYPE_GENERIC
            self.credential.CredentialBlobSize = len(blob)
            self.credential.CredentialBlob = release.ctypes.cast(
                self.buffer, release.ctypes.POINTER(release.ctypes.c_ubyte)
            )

    def CredReadW(self, target, kind, flags, reference):
        self.asked.append((target, kind, flags))
        if self.blob is None:
            return 0
        # `reference` is ctypes.byref(pointer); its object is the pointer to fill.
        reference._obj.contents = self.credential
        return 1

    def CredFree(self, pointer):
        self.freed.append(pointer)


class UpdaterKeyTest(unittest.TestCase):
    def test_the_key_lies_in_the_user_profile(self):
        path = release.updater_key_path({"USERPROFILE": "C:\\Users\\someone"})
        self.assertEqual(path, Path("C:\\Users\\someone") / ".hangar-note-release" / "updater.key")
        self.assertIsNone(release.updater_key_path({}))
        self.assertIn("USERPROFILE", release.updater_key_problem(None))

    def test_the_key_must_be_a_plain_file(self):
        profile = fresh_folder("updater-key")
        path = release.updater_key_path({"USERPROFILE": str(profile)})
        self.assertIn("missing", release.updater_key_problem(path))
        path.parent.mkdir()
        path.mkdir()
        self.assertIn("regular", release.updater_key_problem(path))
        path.rmdir()
        path.write_bytes(b"marker-key-file")
        self.assertIsNone(release.updater_key_problem(path))


class CredentialTest(unittest.TestCase):
    def test_reads_the_generic_credential_and_frees_it(self):
        api = FakeCredentialApi(FAKE_PASSWORD.encode("utf-16-le"))
        self.assertEqual(release.read_generic_credential("hangar-note-updater", api), FAKE_PASSWORD)
        self.assertEqual(api.asked, [("hangar-note-updater", release.CRED_TYPE_GENERIC, 0)])
        self.assertEqual(len(api.freed), 1)

    def test_a_missing_credential_is_none_and_nothing_is_freed(self):
        api = FakeCredentialApi(None)
        self.assertIsNone(release.read_generic_credential("hangar-note-updater", api))
        self.assertEqual(api.freed, [])

    def test_only_utf16_text_counts(self):
        for blob, expected in [
            ((FAKE_PASSWORD + "\0").encode("utf-16-le"), FAKE_PASSWORD),
            ("éĉ-pass".encode("utf-16-le"), "éĉ-pass"),
            (b"", None),
            (b"abc", None),
            ("\0\0".encode("utf-16-le"), None),
            ("a\0b".encode("utf-16-le"), None),
            (b"\x00\xd8", None),
        ]:
            api = FakeCredentialApi(blob)
            self.assertEqual(release.read_generic_credential("x", api), expected, blob)
            self.assertEqual(len(api.freed), 1)

    def test_off_windows_there_is_no_credential(self):
        with mock.patch.object(release, "credential_api", return_value=None):
            self.assertIsNone(release.read_generic_credential("hangar-note-updater"))


class UpdaterSigningTest(unittest.TestCase):
    def setUp(self):
        self.profile = fresh_folder("updater-signing")
        self.key = self.profile / ".hangar-note-release" / "updater.key"
        self.key.parent.mkdir()
        self.key.write_bytes(b"marker-key-file")
        self.env = {"USERPROFILE": str(self.profile)}

    def test_key_and_password_are_found(self):
        signing = release.updater_signing(self.env, lambda target: FAKE_PASSWORD if target == "hangar-note-updater" else None)
        self.assertEqual(signing, release.UpdaterSigning(self.key, FAKE_PASSWORD))

    def test_missing_pieces_abort_before_anything_changes(self):
        output = quiet_fail(self, release.updater_signing, self.env, lambda target: None)
        self.assertIn("hangar-note-updater", output)
        self.assertIn("Nothing was changed", output)
        self.key.unlink()
        output = quiet_fail(self, release.updater_signing, self.env, lambda target: FAKE_PASSWORD)
        self.assertIn("missing", output)
        self.assertNotIn(FAKE_PASSWORD, output)

    def test_a_password_in_the_shell_is_refused_without_naming_it(self):
        env = dict(self.env, tauri_signing_private_key_password=FAKE_PASSWORD)
        output = quiet_fail(self, release.updater_signing, env, lambda target: FAKE_PASSWORD)
        self.assertIn("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", output)
        self.assertNotIn(FAKE_PASSWORD, output)

    def test_only_the_signer_gets_the_key_and_its_password(self):
        signing = release.UpdaterSigning(self.key, FAKE_PASSWORD)
        environ = {
            "PATH": "C:\\bin",
            "FORGEJO_TOKEN": FAKE_TOKEN,
            "TAURI_SIGNING_PRIVATE_KEY": "inline-key",
            "NODE_OPTIONS": "--require x.js",
            "npm_config_userconfig": "x",
            "HANGAR_NOTE_CERT_THUMBPRINT": THUMB,
        }
        env = release.signer_environment(environ, signing)
        self.assertEqual(
            env,
            {
                "PATH": "C:\\bin",
                "TAURI_SIGNING_PRIVATE_KEY_PATH": str(self.key),
                "TAURI_SIGNING_PRIVATE_KEY_PASSWORD": FAKE_PASSWORD,
            },
        )
        # The build never gets them.
        build_env = release.without_secrets(dict(environ, **env))
        self.assertFalse(any(name.startswith("TAURI_SIGNING") for name in build_env))


class UpdateSignatureTest(unittest.TestCase):
    def test_key_ids_and_the_signed_version_are_read(self):
        self.assertEqual(release.minisign_key_id(THROWAWAY_PUBKEY), "41B43F2A44935B45")
        self.assertEqual(release.minisign_key_id(THROWAWAY_SIGNATURE), "41B43F2A44935B45")
        conf = json.loads((release.ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
        self.assertEqual(release.minisign_key_id(conf["plugins"]["updater"]["pubkey"]), PROJECT_PUBKEY_ID)
        self.assertEqual(release.signed_version(THROWAWAY_SIGNATURE), "0.4.0+60")
        for broken in ["", "not base64!", "aGVsbG8="]:
            self.assertIsNone(release.minisign_key_id(broken))
            self.assertIsNone(release.signed_version(broken))

    def test_installed_copies_would_take_only_the_trusted_key_and_version(self):
        self.assertIsNone(release.update_signature_problem(THROWAWAY_SIGNATURE, THROWAWAY_PUBKEY, "0.4.0+60"))
        conf = json.loads((release.ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
        problem = release.update_signature_problem(THROWAWAY_SIGNATURE, conf["plugins"]["updater"]["pubkey"], "0.4.0+60")
        self.assertIn("trusts only key " + PROJECT_PUBKEY_ID, problem)
        self.assertIn("not bound", release.update_signature_problem(THROWAWAY_SIGNATURE, THROWAWAY_PUBKEY, "0.4.0+61"))
        self.assertIn("cannot be read", release.update_signature_problem("x", THROWAWAY_PUBKEY, "0.4.0+60"))


class SignUpdateTest(unittest.TestCase):
    def setUp(self):
        self.folder = fresh_folder("sign-update")
        self.setup = self.folder / "Hangar Note_0.4.0+60_x64-setup.exe"
        self.setup.write_bytes(b"marker-installer-7f3")
        self.sha = release.sha256_hex(self.setup)
        self.key = self.folder / "updater.key"
        self.signing = release.UpdaterSigning(self.key, FAKE_PASSWORD)
        self.seen = []

    def signer(self, signature=THROWAWAY_SIGNATURE, code=0):
        def run(command, **kwargs):
            self.seen.append((command, kwargs["env"]))
            target = Path(command[-1])
            target.with_name(target.name + ".sig").write_bytes(signature.encode("ascii"))
            return mock.Mock(returncode=code)

        return run

    def sign(self, run, version="0.4.0+60"):
        with mock.patch.object(release, "tauri_command", lambda *args: ["node.exe", "tauri.js", *args]), \
                mock.patch.object(release, "updater_pubkey", return_value=THROWAWAY_PUBKEY), \
                mock.patch.object(release.subprocess, "run", run):
            return release.sign_update(self.signing, self.setup, version, self.sha)

    def test_signs_with_the_version_and_only_the_signer_sees_the_password(self):
        stale = self.setup.with_name(self.setup.name + ".sig")
        stale.write_bytes(b"old")
        self.assertEqual(self.sign(self.signer()), THROWAWAY_SIGNATURE)
        command, env = self.seen[0]
        self.assertEqual(command, ["node.exe", "tauri.js", "signer", "sign", "--app-version", "0.4.0+60", str(self.setup)])
        self.assertNotIn(FAKE_PASSWORD, " ".join(command))
        self.assertEqual(env["TAURI_SIGNING_PRIVATE_KEY_PATH"], str(self.key))
        self.assertEqual(env["TAURI_SIGNING_PRIVATE_KEY_PASSWORD"], FAKE_PASSWORD)
        self.assertNotIn(FAKE_PASSWORD, release.os.environ.values())

    def test_a_failed_or_wrong_signature_aborts(self):
        self.assertIn("exit code 1", quiet_fail(self, self.sign, self.signer(code=1)))
        self.assertIn("not bound", quiet_fail(self, self.sign, self.signer(), "0.4.0+61"))
        self.setup.write_bytes(b"changed")
        self.assertIn("changed after", quiet_fail(self, self.sign, self.signer()))


class LatestJsonTest(unittest.TestCase):
    REPO = "owner-x/hangar-note"
    INSTALLER = "Hangar-Note_0.4.0-60_x64-setup.exe"

    def setUp(self):
        self.folder = fresh_folder("latest-json")
        self.url = release.download_url(self.REPO, "v0.4.0-60", self.INSTALLER)
        self.feed = release.latest_json("0.4.0+60", "- Updates in one click.", "2026-11-29T14:00:00Z", THROWAWAY_SIGNATURE, self.url)
        (self.folder / (self.INSTALLER + ".sig")).write_bytes(THROWAWAY_SIGNATURE.encode("ascii"))
        (self.folder / "latest.json").write_bytes(release.latest_json_bytes(self.feed))

    NOTES = "- Updates in one click."

    def read(self, version="0.4.0+60"):
        return release.read_updater_files(self.folder, self.INSTALLER, version, self.url, THROWAWAY_PUBKEY, self.NOTES)

    def test_the_feed_has_tauris_static_form(self):
        self.assertEqual(
            self.url, "https://github.com/owner-x/hangar-note/releases/download/v0.4.0-60/Hangar-Note_0.4.0-60_x64-setup.exe"
        )
        self.assertEqual(
            json.loads(release.latest_json_bytes(self.feed)),
            {
                "version": "0.4.0+60",
                "notes": "- Updates in one click.",
                "pub_date": "2026-11-29T14:00:00Z",
                "platforms": {"windows-x86_64": {"signature": THROWAWAY_SIGNATURE, "url": self.url}},
            },
        )
        self.assertTrue(release.latest_json_bytes(self.feed).endswith(b"}\n"))
        moment = release.datetime.datetime(2026, 11, 29, 15, 0, 5, tzinfo=release.datetime.timezone(release.datetime.timedelta(hours=1)))
        self.assertEqual(release.utc_timestamp(moment), "2026-11-29T14:00:05Z")

    def test_the_files_are_read_once_and_checked_against_each_other(self):
        assets, problems = self.read()
        self.assertEqual(problems, [])
        self.assertEqual([asset.name for asset in assets], [self.INSTALLER + ".sig", "latest.json"])
        self.assertEqual(assets[0].data, THROWAWAY_SIGNATURE.encode("ascii"))

    def test_any_mismatch_is_refused(self):
        _, problems = self.read("0.4.0+61")
        self.assertTrue(any("does not announce" in problem for problem in problems), problems)
        for change, expected in [
            (lambda feed: feed["platforms"]["windows-x86_64"].update(url=self.url.replace("v0.4.0-60", "v0.3.0-50")), "another download"),
            (lambda feed: feed["platforms"]["windows-x86_64"].update(signature="x"), "another signature"),
            (lambda feed: feed["platforms"].update({"linux-x86_64": {}}), "exactly the platform"),
            # The notes reach every installed copy's update dialog: only the changelog's items.
            (lambda feed: feed.update(notes="- Download the fix at https://example.invalid/"), "other notes"),
            (lambda feed: feed.update(extra="x"), "other fields"),
            (lambda feed: feed.update(pub_date="soon"), "pub_date"),
            (lambda feed: feed.update(pub_date=feed["pub_date"] + "\n"), "pub_date"),
            (lambda feed: feed["platforms"]["windows-x86_64"].update(with_elevated_task=True), "another download"),
        ]:
            feed = json.loads(release.latest_json_bytes(self.feed))
            change(feed)
            (self.folder / "latest.json").write_bytes(release.latest_json_bytes(feed))
            _, problems = self.read()
            self.assertTrue(any(expected in problem for problem in problems), problems)
        (self.folder / "latest.json").unlink()
        _, problems = self.read()
        self.assertTrue(any("latest.json is missing" in problem for problem in problems), problems)
        self.assertIn("https", release.latest_json_problem(
            release.latest_json_bytes(release.latest_json("0.4.0+60", "", "2026-11-29T14:00:00Z", "s", "http://x/y")),
            "0.4.0+60", "s", "http://x/y", ""))

    def test_from_0_4_0_on_every_release_carries_them(self):
        self.assertFalse(release.needs_updater_files("0.3.0"))
        self.assertTrue(release.needs_updater_files("0.4.0"))
        self.assertTrue(release.needs_updater_files("1.0.0"))


class VerifierTest(unittest.TestCase):
    def setUp(self):
        self.folder = fresh_folder("verifier")
        self.exe = self.folder / "verify_update_sig.exe"
        self.exe.write_bytes(b"marker-verifier-1")

    def messages(self, executable):
        artifact = {
            "reason": "compiler-artifact",
            "target": {"name": "verify_update_sig", "kind": ["example"]},
            "executable": str(executable),
        }
        other = {"reason": "compiler-artifact", "target": {"name": "hangar-note", "kind": ["lib"]}, "executable": None}
        return "\n".join(["not json", json.dumps(other), json.dumps(artifact), json.dumps({"reason": "build-finished"})])

    def test_the_executable_comes_from_cargos_report(self):
        self.assertEqual(release.verifier_from_messages(self.messages(self.exe)), self.exe)
        self.assertIsNone(release.verifier_from_messages(""))
        self.assertIsNone(release.verifier_from_messages(json.dumps({"reason": "compiler-artifact", "target": {"name": "x", "kind": ["example"]}, "executable": "x"})))

    def test_build_runs_cargo_offline_without_secrets(self):
        seen = []

        def run(command, **kwargs):
            seen.append((command, kwargs["env"]))
            return mock.Mock(returncode=0, stdout=self.messages(self.exe))

        with mock.patch.object(release, "resolve_tool", return_value="cargo.exe"), \
                mock.patch.object(release.subprocess, "run", run), \
                mock.patch.dict(release.os.environ, {"FORGEJO_TOKEN": FAKE_TOKEN}):
            verifier = release.build_verifier()
        command, env = seen[0]
        self.assertEqual(command[:5], ["cargo.exe", "build", "--locked", "--offline", "--message-format=json"])
        self.assertEqual(command[-2:], ["--example", "verify_update_sig"])
        self.assertNotIn("FORGEJO_TOKEN", env)
        self.assertEqual(verifier, release.Verifier(self.exe, release.sha256_hex(self.exe)))

    def test_a_failed_build_aborts(self):
        with mock.patch.object(release, "resolve_tool", return_value="cargo.exe"), \
                mock.patch.object(release.subprocess, "run", return_value=mock.Mock(returncode=101, stdout="")):
            self.assertIn("exit code 101", quiet_fail(self, release.build_verifier))

    def test_the_check_runs_the_unchanged_verifier_with_the_trusted_key(self):
        verifier = release.Verifier(self.exe, release.sha256_hex(self.exe))
        seen = []

        def run(command, **kwargs):
            seen.append((command, kwargs["env"]))
            return mock.Mock(returncode=0)

        installer, signature = self.folder / "setup.exe", self.folder / "setup.exe.sig"
        with mock.patch.object(release, "updater_pubkey", return_value=THROWAWAY_PUBKEY), \
                mock.patch.object(release.subprocess, "run", run), \
                mock.patch.dict(release.os.environ, {"TAURI_SIGNING_PRIVATE_KEY_PASSWORD": FAKE_PASSWORD}):
            self.assertIsNone(release.verification_problem(verifier, installer, signature, "0.4.0+60"))
            command, env = seen[0]
            self.assertEqual(command, [str(self.exe), str(installer), str(signature), THROWAWAY_PUBKEY, "0.4.0+60"])
            self.assertNotIn("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", env)
            with mock.patch.object(release.subprocess, "run", return_value=mock.Mock(returncode=1)):
                self.assertIn("failed the verification", release.verification_problem(verifier, installer, signature, "0.4.0+60"))
            self.exe.write_bytes(b"swapped")
            self.assertIn("changed after it was built", release.verification_problem(verifier, installer, signature, "0.4.0+60"))
        self.assertEqual(len(seen), 1)


class LinuxFilesTest(unittest.TestCase):
    """ADR 0035: the Linux step with dummies. No network, no gh, no signer, no real bundle."""

    VERSION = "0.9.0+231"
    REPO = "owner-x/hangar-note"
    INSTALLER = "Hangar-Note_0.9.0-231_x64-setup.exe"
    APPIMAGE = "Hangar-Note_0.9.0-231_amd64.AppImage"
    DEB = "Hangar-Note_0.9.0-231_amd64.deb"
    NOTES = "- Linux beta."

    def setUp(self):
        self.root = fresh_folder("linux")
        self.folder = self.root / "0.9.0-231"
        self.folder.mkdir()
        (self.folder / self.INSTALLER).write_bytes(b"installer")
        self.url = release.download_url(self.REPO, "v0.9.0", self.INSTALLER)
        feed = release.latest_json("0.9.0+231", self.NOTES, "2026-12-20T10:00:00Z", THROWAWAY_SIGNATURE, self.url)
        (self.folder / "latest.json").write_bytes(release.latest_json_bytes(feed))
        (self.folder / (self.INSTALLER + ".sig")).write_bytes(THROWAWAY_SIGNATURE.encode("ascii"))
        release.write_checksums(self.folder, [self.INSTALLER])

    def bundles(self, name="Hangar Note_0.9.0+231_amd64"):
        download = fresh_folder("linux-download")
        (download / "appimage").mkdir()
        (download / "deb").mkdir()
        (download / "appimage" / (name + ".AppImage")).write_bytes(b"appimage-bytes")
        (download / "deb" / (name + ".deb")).write_bytes(b"deb-bytes")
        return download

    def test_the_feed_may_name_the_tag_with_or_without_the_build_number(self):
        for tag in ("v0.9.0", "v0.9.0-231"):
            with self.subTest(tag=tag):
                url = release.download_url(self.REPO, tag, self.INSTALLER)
                feed = release.latest_json(self.VERSION, self.NOTES, "2026-12-20T10:00:00Z", THROWAWAY_SIGNATURE, url)
                (self.folder / "latest.json").write_bytes(release.latest_json_bytes(feed))
                _, setup = release.read_release_manifest(self.folder, self.VERSION, self.REPO)
                self.assertEqual(setup, self.INSTALLER)
        foreign = release.download_url(self.REPO, "v0.9.0-230", self.INSTALLER)
        feed["platforms"]["windows-x86_64"]["url"] = foreign
        (self.folder / "latest.json").write_bytes(release.latest_json_bytes(feed))
        self.assertIn(
            "another download",
            quiet_fail(self, release.read_release_manifest, self.folder, self.VERSION, self.REPO),
        )

    def test_the_names_carry_the_shown_version(self):
        self.assertEqual(release.linux_bundle_names(self.VERSION), (self.APPIMAGE, self.DEB))
        self.assertEqual(release.LINUX_PLATFORM, "linux-x86_64-appimage")

    def test_a_folder_has_both_linux_files_or_neither(self):
        self.assertIsNone(release.linux_names_in(self.folder, self.VERSION))
        (self.folder / self.APPIMAGE).write_bytes(b"x")
        self.assertIn("only one", quiet_fail(self, release.linux_names_in, self.folder, self.VERSION))
        (self.folder / self.DEB).write_bytes(b"y")
        self.assertEqual(release.linux_names_in(self.folder, self.VERSION), (self.APPIMAGE, self.DEB))

    def test_the_bundles_are_found_in_the_artifact_by_version(self):
        found = release.find_linux_bundles(self.bundles(), self.VERSION)
        self.assertEqual(found.appimage.name, "Hangar Note_0.9.0+231_amd64.AppImage")
        self.assertEqual(found.deb_sha256, release.sha256_hex(found.deb))
        self.assertIsNone(release.find_linux_bundles(self.root / "nothing-here", self.VERSION))
        # A bundle of another build is refused: it would announce what the release is not.
        other = self.bundles("Hangar Note_0.9.0+230_amd64")
        self.assertIn("not a bundle of version", quiet_fail(self, release.find_linux_bundles, other, self.VERSION))
        # Two of a kind are refused too.
        twice = self.bundles()
        (twice / "deb" / "Hangar Note_0.9.0+231_amd64-copy.deb").write_bytes(b"z")
        self.assertIn("exactly one", quiet_fail(self, release.find_linux_bundles, twice, self.VERSION))

    def test_only_a_finished_green_push_run_on_main_counts(self):
        def runs(**changes):
            run = {
                "databaseId": 7,
                "status": "completed",
                "conclusion": "success",
                "event": "push",
                "headBranch": "main",
                "headSha": COMMIT,
            }
            run.update(changes)
            return json.dumps([run])

        self.assertEqual(release.pick_ci_run(runs(), COMMIT), (7, None))
        for changes, expected in [
            ({"status": "in_progress"}, "not finished"),
            ({"conclusion": "failure"}, "did not succeed"),
            ({"conclusion": None}, "did not succeed"),
            ({"event": "pull_request"}, "no CI run"),
            ({"headBranch": "feature"}, "no CI run"),
            # gh's --commit filter is not trusted: the run's own head commit must be the release commit.
            ({"headSha": "f" * 40}, "no CI run"),
            ({"headSha": None}, "no CI run"),
            ({"databaseId": "7"}, "not readable"),
            ({"databaseId": True}, "not readable"),
        ]:
            run_id, problem = release.pick_ci_run(runs(**changes), COMMIT)
            self.assertIsNone(run_id)
            self.assertIn(expected, problem, changes)
        self.assertIn("not readable", release.pick_ci_run("not json", COMMIT)[1])
        self.assertIn("not readable", release.pick_ci_run("{}", COMMIT)[1])
        self.assertIn("no CI run", release.pick_ci_run("[]", COMMIT)[1])

    def test_the_download_only_lists_and_downloads_runs_and_starts_none(self):
        seen = []

        def gh(argv, allowed=(0,), input_text=None):
            seen.append(argv)
            if argv[1:3] == ["run", "list"]:
                run = {
                    "databaseId": 42,
                    "status": "completed",
                    "conclusion": "success",
                    "event": "push",
                    "headBranch": "main",
                    "headSha": COMMIT,
                }
                return mock.Mock(stdout=json.dumps([run]))
            return mock.Mock(stdout="")

        target = self.root / "download"
        with mock.patch.object(release, "gh_run", gh), \
                mock.patch.object(release, "resolve_tool", lambda name: "gh"), \
                mock.patch.object(release, "github_repository", lambda: ("url", self.REPO)), \
                contextlib.redirect_stdout(io.StringIO()):
            release.download_linux_bundles(COMMIT, target)
        self.assertEqual([argv[1:3] for argv in seen], [["run", "list"], ["run", "download"]])
        self.assertIn(COMMIT, seen[0])
        # The repository is named with its host, so a GH_HOST in the environment changes nothing.
        for argv in seen:
            self.assertEqual(argv[argv.index("--repo") + 1], "github.com/" + self.REPO)
        self.assertIn("linux-bundles", seen[1])
        self.assertIn("42", seen[1])
        # Nothing that would start, restart or dispatch a run.
        for argv in seen:
            self.assertNotIn(argv[1], {"workflow", "api"})
            self.assertNotIn("rerun", argv)
        self.assertTrue(target.is_dir())

    def test_the_attestation_is_checked_as_an_argv_for_the_workflow_ref_and_commit(self):
        seen = []

        def gh(argv, allowed=(0,), input_text=None):
            seen.append(argv)
            return mock.Mock(stdout="[]")

        appimage = self.root / "Some App.AppImage"
        with mock.patch.object(release, "gh_run", gh), \
                mock.patch.object(release, "resolve_tool", lambda name: "gh"), \
                mock.patch.object(release, "github_repository", lambda: ("url", self.REPO)):
            release.verify_linux_attestation(appimage, COMMIT)
        self.assertEqual(len(seen), 1)
        argv = seen[0]
        self.assertEqual(argv[:3], ["gh", "attestation", "verify"])
        # A path with a space stays one argument; nothing is a shell text.
        self.assertEqual(argv[3], str(appimage))
        self.assertEqual(argv[argv.index("--repo") + 1], self.REPO)
        self.assertEqual(
            argv[argv.index("--signer-workflow") + 1], self.REPO + "/.github/workflows/ci.yml"
        )
        self.assertEqual(argv[argv.index("--source-ref") + 1], "refs/heads/main")
        self.assertEqual(argv[argv.index("--source-digest") + 1], COMMIT)
        self.assertIn("--deny-self-hosted-runners", argv)

    def test_a_failed_attestation_stops_before_anything_is_signed(self):
        def gh(argv, allowed=(0,), input_text=None):
            release.fail("gh attestation verify failed: no matching attestation")

        with mock.patch.object(release, "gh_run", gh), \
                mock.patch.object(release, "resolve_tool", lambda name: "gh"), \
                mock.patch.object(release, "github_repository", lambda: ("url", self.REPO)):
            self.assertIn(
                "attestation", quiet_fail(self, release.verify_linux_attestation, self.root / "x.AppImage", COMMIT)
            )

    def test_a_run_that_is_not_ready_downloads_nothing(self):
        def gh(argv, allowed=(0,), input_text=None):
            return mock.Mock(stdout="[]")

        with mock.patch.object(release, "gh_run", gh), \
                mock.patch.object(release, "resolve_tool", lambda name: "gh"), \
                mock.patch.object(release, "github_repository", lambda: ("url", self.REPO)):
            self.assertIn("no CI run", quiet_fail(self, release.download_linux_bundles, COMMIT, self.root / "never"))
        self.assertFalse((self.root / "never").exists())

    def collect(self, verified=None, bundles=None):
        bundles = bundles or release.find_linux_bundles(self.bundles(), self.VERSION)
        with mock.patch.object(release, "verification_problem", return_value=verified):
            return release.collect_linux(
                bundles, THROWAWAY_SIGNATURE, self.VERSION, self.folder, release.Verifier(Path("v"), "0"), self.REPO
            )

    def test_a_bundle_that_changes_after_it_was_found_is_not_collected(self):
        bundles = release.find_linux_bundles(self.bundles(), self.VERSION)
        before = (self.folder / "latest.json").read_bytes()
        bundles.appimage.write_bytes(b"swapped after the find")
        self.assertIn("changed after it was found", quiet_fail(self, self.collect, None, bundles))
        for name in (self.APPIMAGE, self.DEB, self.APPIMAGE + ".sig"):
            self.assertFalse((self.folder / name).exists(), name)
        self.assertEqual((self.folder / "latest.json").read_bytes(), before)

    def test_signing_refuses_a_bundle_that_changed_after_it_was_found(self):
        bundles = release.find_linux_bundles(self.bundles(), self.VERSION)
        bundles.appimage.write_bytes(b"swapped after the find")
        message = quiet_fail(
            self, release.sign_update, release.UpdaterSigning(Path("key"), "x"), bundles.appimage, self.VERSION,
            bundles.appimage_sha256,
        )
        self.assertIn("changed after it was checked", message)

    def test_the_feed_must_name_the_installer_download_of_the_github_repository(self):
        data = json.loads((self.folder / "latest.json").read_text(encoding="utf-8"))
        data["platforms"]["windows-x86_64"]["url"] = "https://example.invalid/%s" % self.INSTALLER
        (self.folder / "latest.json").write_bytes(release.latest_json_bytes(data))
        self.assertIn("another download", quiet_fail(self, self.collect))
        self.assertFalse((self.folder / self.APPIMAGE).exists())

    def test_collecting_lists_both_files_and_names_the_appimage_for_the_updater(self):
        setup, names = self.collect()
        self.assertEqual((setup, names), (self.INSTALLER, [self.APPIMAGE, self.DEB]))
        sums = (self.folder / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines()
        self.assertEqual([line.split("  ")[1] for line in sums], [self.INSTALLER, self.APPIMAGE, self.DEB])
        feed = json.loads((self.folder / "latest.json").read_text(encoding="utf-8"))
        self.assertEqual(list(feed["platforms"]), ["windows-x86_64", "linux-x86_64-appimage"])
        self.assertEqual(
            feed["platforms"]["linux-x86_64-appimage"],
            {"signature": THROWAWAY_SIGNATURE, "url": release.download_url(self.REPO, "v0.9.0", self.APPIMAGE)},
        )
        # The Windows entry stays as the Windows run wrote it.
        self.assertEqual(feed["platforms"]["windows-x86_64"]["url"], self.url)
        self.assertEqual((self.folder / (self.APPIMAGE + ".sig")).read_bytes(), THROWAWAY_SIGNATURE.encode("ascii"))

    def test_a_signature_that_does_not_verify_leaves_nothing_behind(self):
        before = (self.folder / "latest.json").read_bytes()
        self.assertIn("failed", quiet_fail(self, self.collect, "the updater signature failed"))
        for name in (self.APPIMAGE, self.DEB, self.APPIMAGE + ".sig"):
            self.assertFalse((self.folder / name).exists(), name)
        self.assertEqual((self.folder / "latest.json").read_bytes(), before)

    def test_collecting_needs_the_windows_release_first(self):
        (self.folder / "latest.json").unlink()
        self.assertIn("run --version first", quiet_fail(self, self.collect))

    def test_the_checked_release_reads_with_and_without_linux(self):
        pubkey = THROWAWAY_PUBKEY
        # Without Linux: as always.
        assets, problems = release.read_release_files(self.folder, self.INSTALLER, self.root)
        self.assertEqual((problems, [asset.name for asset in assets]), ([], [self.INSTALLER, "SHA256SUMS.txt"]))
        self.collect()
        # The Windows-only reading now refuses the longer list, and the Linux one accepts it.
        _, problems = release.read_release_files(self.folder, self.INSTALLER, self.root)
        self.assertTrue(any("exactly" in problem for problem in problems), problems)
        assets, problems = release.read_release_files(self.folder, self.INSTALLER, self.root, (self.APPIMAGE, self.DEB))
        self.assertEqual(problems, [])
        self.assertEqual([asset.name for asset in assets], [self.INSTALLER, "SHA256SUMS.txt", self.APPIMAGE, self.DEB])
        linux = (self.APPIMAGE, release.download_url(self.REPO, "v0.9.0", self.APPIMAGE))
        # The throwaway signature belongs to another version; its binding is tested elsewhere.
        with mock.patch.object(release, "update_signature_problem", return_value=None):
            updater, problems = release.read_updater_files(
                self.folder, self.INSTALLER, self.VERSION, self.url, pubkey, self.NOTES, linux
            )
        self.assertEqual(problems, [])
        self.assertEqual([asset.name for asset in updater], [self.INSTALLER + ".sig", "latest.json", self.APPIMAGE + ".sig"])
        # A feed without the Linux entry no longer matches a folder that has the Linux files.
        with mock.patch.object(release, "update_signature_problem", return_value=None):
            _, problems = release.read_updater_files(self.folder, self.INSTALLER, self.VERSION, self.url, pubkey, self.NOTES)
        self.assertTrue(any("exactly the platform" in problem for problem in problems), problems)
        # A changed bundle is caught by its hash.
        (self.folder / self.DEB).write_bytes(b"swapped")
        _, problems = release.read_release_files(self.folder, self.INSTALLER, self.root, (self.APPIMAGE, self.DEB))
        self.assertTrue(any("does not match" in problem for problem in problems), problems)

    def test_the_linux_entry_must_match_the_files_beside_it(self):
        self.collect()
        linux_url = release.download_url(self.REPO, "v0.9.0", self.APPIMAGE)
        data = (self.folder / "latest.json").read_bytes()
        ok = release.latest_json_problem(data, self.VERSION, THROWAWAY_SIGNATURE, self.url, self.NOTES, (THROWAWAY_SIGNATURE, linux_url))
        self.assertIsNone(ok)
        for change, expected in [
            (lambda feed: feed["platforms"]["linux-x86_64-appimage"].update(url=linux_url.replace(".AppImage", ".deb")), "another download"),
            (lambda feed: feed["platforms"]["linux-x86_64-appimage"].update(signature="x"), "another signature"),
            (lambda feed: feed["platforms"].update({"linux-x86_64": feed["platforms"]["linux-x86_64-appimage"]}), "exactly the platform"),
            (lambda feed: feed["platforms"].pop("linux-x86_64-appimage"), "exactly the platform"),
        ]:
            feed = json.loads(data)
            change(feed)
            problem = release.latest_json_problem(
                release.latest_json_bytes(feed), self.VERSION, THROWAWAY_SIGNATURE, self.url, self.NOTES, (THROWAWAY_SIGNATURE, linux_url)
            )
            self.assertIn(expected, problem)

    def test_completing_uploads_the_linux_files_and_the_two_that_announce_them(self):
        files = [
            release.Asset(name, b"", "0")
            for name in (self.INSTALLER, self.INSTALLER + ".sig", self.APPIMAGE, self.APPIMAGE + ".sig", self.DEB, "SHA256SUMS.txt", "latest.json")
        ]
        names = release.complete_names(files)
        self.assertEqual(names, [self.APPIMAGE, self.APPIMAGE + ".sig", self.DEB, "SHA256SUMS.txt", "latest.json"])
        paths = [Path("release") / name for name in names]
        upload, publish = release.github_complete_commands("gh", "v0.9.0", "o/r", paths, False, False)
        self.assertEqual(upload[:4], ["gh", "release", "upload", "v0.9.0"])
        self.assertIn("--clobber", upload)
        self.assertEqual(publish, ["gh", "release", "edit", "v0.9.0", "--repo", "o/r", "--draft=false", "--latest"])
        self.assertNotIn("--latest", release.github_complete_commands("gh", "v0.9.0", "o/r", paths, True, False)[1])
        # A draft stays a draft; nothing in these commands pushes or creates anything.
        self.assertEqual(len(release.github_complete_commands("gh", "v0.9.0", "o/r", paths, False, True)), 1)
        for argv in (upload, publish):
            self.assertNotIn("create", argv)
            self.assertNotIn("push", argv)

    def test_only_a_draft_without_the_linux_files_is_completed(self):
        def view(draft, *names):
            return {"isDraft": draft, "assets": [{"name": name} for name in names]}

        self.assertIsNone(release.complete_problem(view(True, self.INSTALLER), self.APPIMAGE))
        self.assertIn("published already", release.complete_problem(view(False, self.INSTALLER), self.APPIMAGE))
        self.assertIn("already", release.complete_problem(view(True, self.APPIMAGE), self.APPIMAGE))
        self.assertIn("not readable", release.complete_problem(None, self.APPIMAGE))
        self.assertIn("not readable", release.complete_problem({}, self.APPIMAGE))

    def assets(self, *names):
        return [release.Asset(name, name.encode(), release.hashlib.sha256(name.encode()).hexdigest()) for name in names]

    def draft(self, assets, draft=True, wrong=None, missing_digest=None):
        listed = []
        for asset in assets:
            digest = "sha256:" + asset.sha256
            if asset.name == wrong:
                digest = "sha256:" + "0" * 64
            listed.append({"name": asset.name, "digest": None if asset.name == missing_digest else digest})
        return {"isDraft": draft, "assets": listed}

    def test_a_draft_is_published_only_with_every_file_and_its_hash(self):
        names = (self.INSTALLER, self.INSTALLER + ".sig", self.APPIMAGE, self.APPIMAGE + ".sig", self.DEB, "SHA256SUMS.txt", "latest.json")
        files = self.assets(*names)
        self.assertIsNone(release.draft_problem(self.draft(files), files))
        self.assertIn("published already", release.draft_problem(self.draft(files, draft=False), files))
        # A missing file, an extra file, a changed file, and a file GitHub reports no hash for.
        self.assertIn("missing: %s.sig" % self.INSTALLER, release.draft_problem(self.draft(files[:1] + files[2:]), files))
        extra = self.draft(files)
        extra["assets"].append({"name": "foreign.txt", "digest": "sha256:" + "1" * 64})
        self.assertIn("unexpected: foreign.txt", release.draft_problem(extra, files))
        self.assertIn("SHA-256", release.draft_problem(self.draft(files, wrong=self.DEB), files))
        self.assertIn("SHA-256", release.draft_problem(self.draft(files, missing_digest="latest.json"), files))
        self.assertIn("not readable", release.draft_problem(None, files))

    def test_a_missing_digest_comes_from_the_rest_api(self):
        files = self.assets(self.INSTALLER)
        api = "https://api.github.com/repos/%s/releases/assets/55" % self.REPO
        listed = {"isDraft": True, "assets": [{"name": self.INSTALLER, "apiUrl": api}]}
        seen = []

        def gh(argv, allowed=(0,), input_text=None):
            seen.append(argv)
            if argv[1] == "api":
                return mock.Mock(returncode=0, stdout=json.dumps({"digest": "sha256:" + files[0].sha256}))
            return mock.Mock(returncode=0, stdout=json.dumps(listed))

        with mock.patch.object(release, "gh_run", gh):
            view = release.draft_view("gh", "github.com/" + self.REPO, "v0.9.0")
        self.assertEqual(seen[1], ["gh", "api", "--hostname", "github.com", "repos/%s/releases/assets/55" % self.REPO])
        self.assertIsNone(release.draft_problem(view, files))
        # An apiUrl that does not belong to this repository is never called.
        listed["assets"][0]["apiUrl"] = "https://api.github.com/repos/other/repo/releases/assets/55"
        seen.clear()
        with mock.patch.object(release, "gh_run", gh):
            view = release.draft_view("gh", "github.com/" + self.REPO, "v0.9.0")
        self.assertEqual(len(seen), 1)
        self.assertIn("SHA-256", release.draft_problem(view, files))

    def complete_flow(self, files, windows_only, views, tag_exists=True):
        """Runs complete_github with gh and the tag check mocked; returns the gh commands run."""
        self.folder.mkdir(exist_ok=True)
        for asset in files:
            (self.folder / asset.name).write_bytes(asset.data)
        rel = release.Release("0.9.0", self.VERSION, self.folder)
        ran = []
        queue = list(views)

        def gh(argv, allowed=(0,), input_text=None):
            ran.append(argv)
            if argv[1:3] == ["release", "view"]:
                return mock.Mock(returncode=0, stdout=json.dumps(queue.pop(0)))
            return mock.Mock(returncode=0, stdout="")

        with mock.patch.object(release, "gh_run", gh), \
                mock.patch.object(release, "remote_tag_exists", return_value=tag_exists), \
                contextlib.redirect_stdout(io.StringIO()):
            release.complete_github(
                rel, files, "gh", "push-url", "github.com/" + self.REPO, "v0.9.0", COMMIT, False, False, False, windows_only
            )
        return ran

    def test_a_windows_only_draft_is_published_without_upload_or_push(self):
        files = self.assets(self.INSTALLER, self.INSTALLER + ".sig", "SHA256SUMS.txt", "latest.json")
        view = self.draft(files)
        ran = self.complete_flow(files, True, [view, view])
        verbs = [argv[1:3] for argv in ran]
        self.assertEqual(verbs, [["release", "view"], ["release", "view"], ["release", "edit"]])
        self.assertIn("--draft=false", ran[-1])
        for argv in ran:
            self.assertNotIn(argv[1], {"push", "upload", "create"})

    def test_a_windows_only_draft_with_a_foreign_file_is_not_published(self):
        files = self.assets(self.INSTALLER, self.INSTALLER + ".sig", "SHA256SUMS.txt", "latest.json")
        view = self.draft(files)
        view["assets"].append({"name": "foreign.txt", "digest": "sha256:" + "1" * 64})
        self.assertIn("unexpected: foreign.txt", quiet_fail(self, self.complete_flow, files, True, [view]))

    def test_the_linux_draft_is_checked_after_the_upload_and_before_it_is_published(self):
        names = (self.INSTALLER, self.INSTALLER + ".sig", self.APPIMAGE, self.APPIMAGE + ".sig", self.DEB, "SHA256SUMS.txt", "latest.json")
        files = self.assets(*names)
        before = self.draft([a for a in files if a.name in (self.INSTALLER, self.INSTALLER + ".sig", "SHA256SUMS.txt", "latest.json")])
        ran = self.complete_flow(files, False, [before, self.draft(files)])
        self.assertEqual(
            [argv[1:3] for argv in ran], [["release", "view"], ["release", "upload"], ["release", "view"], ["release", "edit"]]
        )
        # The upload landed wrong: the release stays a draft.
        stderr = quiet_fail(self, self.complete_flow, files, False, [before, self.draft(files, wrong=self.APPIMAGE)])
        self.assertIn("stays a draft", stderr)

    def test_windows_only_needs_complete_and_a_folder_without_linux(self):
        with mock.patch.object(release.sys, "argv", ["release.py", "--publish", "github", "--windows-only"]), \
                contextlib.redirect_stderr(io.StringIO()):
            with mock.patch.object(release, "release_dir", return_value=self.root), self.assertRaises(SystemExit):
                release.main()
        self.collect()
        rel = release.Release("0.9.0", self.VERSION, self.folder)
        with mock.patch.object(release, "checked_files", return_value=[]):
            self.assertIn("holds the Linux files already", quiet_fail(self, release.publish_github, rel, False, False, False, False, True, True))

    def test_the_follow_up_command_carries_the_flags_of_the_publication(self):
        rel = release.Release("0.9.0", self.VERSION, self.folder)
        order = []

        def download(commit, folder):
            order.append("download")
            Path(folder).mkdir(parents=True)
            shutil.copytree(self.bundles(), folder, dirs_exist_ok=True)

        def verifier():
            order.append("verifier")
            return release.Verifier(Path("v"), "0")

        def run(prerelease, unsigned):
            out = io.StringIO()
            with mock.patch.object(release, "resolve_release", return_value=rel), \
                    mock.patch.object(release, "local_tag_commit", return_value=COMMIT), \
                    mock.patch.object(release, "git", return_value="parent"), \
                    mock.patch.object(release, "build_commit_problem", return_value=None), \
                    mock.patch.object(release, "github_repository", return_value=("url", self.REPO)), \
                    mock.patch.object(release, "updater_signing", return_value=release.UpdaterSigning(Path("key"), "x")), \
                    mock.patch.object(release, "updater_pubkey", return_value=THROWAWAY_PUBKEY), \
                    mock.patch.object(release, "require_signature", return_value=not unsigned), \
                    mock.patch.object(release, "build_verifier", verifier), \
                    mock.patch.object(release, "download_linux_bundles", download), \
                    mock.patch.object(release, "verify_linux_attestation", lambda path, commit: order.append("attest " + Path(path).suffix)), \
                    mock.patch.object(release, "sign_update", lambda *args: order.append("sign") or THROWAWAY_SIGNATURE), \
                    mock.patch.object(release, "verification_problem", return_value=None), \
                    contextlib.redirect_stdout(out):
                release.add_linux("0.9.0", None, False, prerelease, unsigned)
            return out.getvalue()

        plain = run(False, False)
        self.assertIn("--publish github --release 0.9.0 --complete\n", plain)
        self.assertNotIn("--prerelease", plain)
        # The verifier is built before the artifact is downloaded, and its provenance is checked
        # before the updater key signs it.
        self.assertEqual(order, ["verifier", "download", "attest .AppImage", "attest .deb", "sign"])
        for name in (self.APPIMAGE, self.DEB, self.APPIMAGE + ".sig"):
            (self.folder / name).unlink()
        flagged = run(True, True)
        self.assertIn("--publish github --release 0.9.0 --prerelease --allow-unsigned --complete", flagged)
        self.assertIn("--complete --windows-only", flagged)

    def test_the_windows_publication_does_not_change_without_linux(self):
        # The command line without the new options still parses as before, and the new modes are
        # separate from --version and --publish.
        with mock.patch.object(release.sys, "argv", ["release.py", "--complete", "--linux", "0.9.0"]), \
                contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            release.main()
        with mock.patch.object(release.sys, "argv", ["release.py", "--next", "0.9.0", "--complete"]), \
                mock.patch.object(release, "release_dir", return_value=self.root), \
                contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            release.main()


class NoticesProblemTest(unittest.TestCase):
    """--version refuses to build while THIRD_PARTY_NOTICES.md does not match the lock files, on
    copies of the repository's files under tests/.tmp."""

    def setUp(self):
        self.root = fresh_folder("notices")
        (self.root / "src-tauri").mkdir()
        for name in ("THIRD_PARTY_NOTICES.md", "src-tauri/Cargo.lock", "pnpm-lock.yaml"):
            shutil.copyfile(release.ROOT / name, self.root / name)
        self.lock = self.root / "src-tauri" / "Cargo.lock"

    def test_the_repository_files_pass(self):
        self.assertIsNone(release.notices_problem(self.root))

    def test_the_release_version_in_cargo_lock_passes(self):
        bumped = release.replace_lock_version(self.lock.read_text(encoding="utf-8"), "9.8.7+654")
        self.assertIsNotNone(bumped)
        self.lock.write_text(bumped, encoding="utf-8", newline="\n")
        self.assertIsNone(release.notices_problem(self.root))

    def test_a_new_crate_fails(self):
        with open(self.lock, "a", encoding="utf-8", newline="\n") as handle:
            handle.write(
                '\n[[package]]\nname = "newcrate"\nversion = "1.0.0"\n'
                'source = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "00"\n'
            )
        problem = release.notices_problem(self.root)
        self.assertIn("src-tauri/Cargo.lock changed since the file was generated", problem)

    def test_a_new_npm_package_fails(self):
        lock = self.root / "pnpm-lock.yaml"
        text = lock.read_text(encoding="utf-8")
        anchor = "\n  .:\n    dependencies:\n"
        self.assertIn(anchor, text)
        text = text.replace(anchor, anchor + "      zz-new:\n        specifier: ^1.0.0\n        version: 1.0.0\n", 1)
        text += "\n  zz-new@1.0.0: {}\n"
        lock.write_text(text, encoding="utf-8", newline="\n")
        self.assertIn("npm package zz-new 1.0.0 of pnpm-lock.yaml is missing", release.notices_problem(self.root))

    def test_a_missing_file_fails(self):
        (self.root / "THIRD_PARTY_NOTICES.md").unlink()
        self.assertIsNotNone(release.notices_problem(self.root))


if __name__ == "__main__":
    unittest.main()
