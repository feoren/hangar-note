# Security Policy

Hangar Note stores your notes on your machine, so security reports are taken seriously.

## Reporting a vulnerability

Please **do not open a public issue.** Use GitHub's
[private vulnerability reporting](../../security/advisories/new) instead. Include the Hangar Note
version, your operating system, steps to reproduce and the impact you expect.

You will get an initial response within a week. Once a fix is released, the advisory is published with
credit to you unless you prefer otherwise.

## Supported versions

Only the latest release receives security fixes. From 0.4.0 on, Hangar Note updates itself: updates
are signed with the release key and verified, together with the version they were signed for,
before they are installed, and only after you click.

## Network access

Hangar Note itself makes two kinds of requests. The first is a speech model for dictation: only
after you agree to the question that names it, its size and its source, from Hugging Face and its
download host over HTTPS only, checked against a pinned size and SHA-256 before use. Hugging Face
sees your IP address, the time and the user agent `HangarNote/<version>`. The second: ten seconds after the start and then once a day (an
hour later if it could not get through) it fetches `latest.json` of the latest release from `github.com` over HTTPS only (GitHub
redirects to its download host), and the installer from there when you choose to install. GitHub
sees your IP address, the time and the user agent `tauri-plugin-updater/<version>`; no note, file
name or setting is sent. Turn the automatic check off under _Settings > Updates_.

## Microphone

Dictation is off by default. While it is on, the microphone is open only while you hold the
dictation key or after you click its button, for at most a minute. It closes when a window that
has the focus loses it; a recording started in a visible window without the focus runs until you
end it, at most that minute. The backend alone records; on Windows the windows' pages are also
denied the microphone. Audio stays in memory, is never written, logged or sent, and speech is recognized on your computer.

## Scope

In scope, for example:

- a note, file or link that makes Hangar Note run code you did not ask for
- the frontend reaching backend capabilities that were not explicitly granted
- notes or secrets leaking into logs, config files or places the settings do not describe
- bypassing the update signature check
