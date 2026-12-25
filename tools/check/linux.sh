#!/bin/bash
# Runs inside the container of tools/check_all.py, in the project's folder: the check suite on
# Linux, then the lints for macOS. Each step ends with a line "@@ <name> <exit code> <seconds>",
# which the caller counts; a step that never reports is a failure there.
set -u

step() {
  local name=$1 start=$SECONDS code
  shift
  echo "=== $name"
  "$@" 2>&1
  code=$?
  echo "@@ $name $code $((SECONDS - start))"
}

# Some tests and tools expect a repository; its history does not matter to them.
git init -q . && git add -A && git -c user.name=check -c user.email=check@example.com commit -qm check

core=crates/hangar-note-core/Cargo.toml
app=src-tauri/Cargo.toml

step linux-install pnpm install --frozen-lockfile --store-dir /cache/pnpm
step linux-format pnpm format:check
step linux-lint pnpm lint
step linux-test pnpm test
step linux-build pnpm build

export CARGO_TARGET_DIR=/cache/linux
step linux-core-fmt cargo fmt --manifest-path $core --check
step linux-core-clippy cargo clippy --manifest-path $core --all-targets --locked -- -D warnings
step linux-core-test cargo test --manifest-path $core --locked --no-fail-fast
step linux-app-fmt cargo fmt --manifest-path $app --check
step linux-app-clippy cargo clippy --manifest-path $app --all-targets --locked -- -D warnings
step linux-app-test cargo test --manifest-path $app --locked --no-fail-fast

# macOS: lints only. They need no linked C code, so a stand-in compiler writes empty objects
# instead of Apple's SDK, which may not leave a Mac. No macOS test runs here.
mkdir -p /tmp/mac
cat > /tmp/mac/cc <<'X'
#!/bin/sh
o=; p=
for a in "$@"; do [ "$p" = -o ] && o=$a; p=$a; done
case " $* " in *" -E "*) exec clang -E -x c "$p" 2>/dev/null ;; esac
[ -n "$o" ] && : > "$o"
exit 0
X
cat > /tmp/mac/ar <<'X'
#!/bin/sh
for a in "$@"; do case $a in *.a) : > "$a" ;; esac; done
exit 0
X
chmod +x /tmp/mac/cc /tmp/mac/ar
export CC_aarch64_apple_darwin=/tmp/mac/cc CXX_aarch64_apple_darwin=/tmp/mac/cc \
  AR_aarch64_apple_darwin=/tmp/mac/ar RANLIB_aarch64_apple_darwin=/bin/true \
  SDKROOT=/ DOCS_RS=1 CARGO_TARGET_DIR=/cache/macos
step macos-core-clippy cargo clippy --target aarch64-apple-darwin --manifest-path $core --all-targets --locked -- -D warnings
step macos-app-clippy cargo clippy --target aarch64-apple-darwin --manifest-path $app --all-targets --locked -- -D warnings
