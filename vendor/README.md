# Vendored crates

Unmodified copies of crates from the Hangar repository (MIT, same owner), used for the shared
project notes (ADR 0021): the notes key ring, the sealed note files and the notes recovery code
must stay bit identical with what Hangar writes, so Hangar Note builds Hangar's own code instead of
a second implementation.

| Crate                  | Origin in the Hangar repository | Commit                                     |
| ---------------------- | ------------------------------- | ------------------------------------------ |
| `hangar-team-crypto`   | `crates/hangar-team-crypto`     | `eedbfa40224dbcd0c1970cc9b34a1b05793e4491` |
| `hangar-team-protocol` | `crates/hangar-team-protocol`   | `eedbfa40224dbcd0c1970cc9b34a1b05793e4491` |

Each folder is `git archive` of that commit, checked with `diff -r`. Only the copy's own
`Cargo.lock` was left out (Hangar Note's crates have their own lock files); `target/` is never
copied.

Do not change anything here. To take over a newer version, replace a whole folder with the same
crate of a newer commit and update the commit in this table, then run the check suite: the core
crate's tests carry Hangar's known answers and fail on any change of the format.
