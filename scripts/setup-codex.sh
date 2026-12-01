#!/usr/bin/env bash
# Prepare a Codex Cloud environment so tasks build and test offline.
# Run it as the environment's setup script (it has network access):
#   bash scripts/setup-codex.sh
# Versions come from the repository, so the script stays in step with
# rust-toolchain.toml, Cargo.lock and the CI tool pins (.github/workflows/ci.yml).
# After Cargo.lock or the toolchain pin changes, reset the environment cache
# (or run this again) so the cached crates and toolchain match.
set -euo pipefail
cd "$(dirname "$0")/.."

# Who and where, so a failed or skipped setup is easy to diagnose from the log.
printf 'setup-codex: user=%s home=%s RUSTUP_HOME=%s CARGO_HOME=%s\n' \
  "$(id -un)" "$HOME" "${RUSTUP_HOME:-$HOME/.rustup}" "${CARGO_HOME:-$HOME/.cargo}"

toolchain=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
nextest=$(sed -n 's/^ *NEXTEST: "\(.*\)"/\1/p' .github/workflows/ci.yml)
llvm_cov=$(sed -n 's/^ *LLVM_COV: "\(.*\)"/\1/p' .github/workflows/ci.yml)
for value in "$toolchain" "$nextest" "$llvm_cov"; do
  if [ -z "$value" ]; then
    printf 'setup-codex: could not read a pinned version\n' >&2
    exit 1
  fi
done

# System libraries for Slint, plus Xvfb and D-Bus for the native smoke suite.
packages=(build-essential pkg-config libfontconfig-dev libxkbcommon-x11-0 libxfixes3 xvfb dbus)
# Optional: many images already have them, and some setup users can't install.
install_packages() {
  local sudo=()
  if [ "$(id -u)" -ne 0 ]; then
    command -v sudo >/dev/null || return 1
    sudo=(sudo -n)
  fi
  "${sudo[@]}" apt-get update &&
    "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends "${packages[@]}"
}
if command -v apt-get >/dev/null && ! install_packages; then
  printf 'setup-codex: warning: could not install system packages; continuing\n' >&2
fi

# The pinned toolchain, with the components lint and coverage need.
rustup toolchain install "$toolchain" --profile minimal -c rustfmt,clippy,llvm-tools-preview

# Every crate in Cargo.lock, so later builds work without the network.
cargo fetch --locked

# Test tools, prebuilt, at the versions CI uses.
bin="${CARGO_HOME:-$HOME/.cargo}/bin"
mkdir -p "$bin"
fetch() { curl -fsSL --retry 5 --retry-all-errors --retry-delay 5 "$1" | tar xzf - -C "$bin"; }
fetch "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$nextest/cargo-nextest-$nextest-x86_64-unknown-linux-gnu.tar.gz"
fetch "https://github.com/taiki-e/cargo-llvm-cov/releases/download/v$llvm_cov/cargo-llvm-cov-x86_64-unknown-linux-gnu.tar.gz"

# A warm build, so the first task doesn't start from scratch.
cargo build --workspace --all-targets --locked

# Prove the tools that tasks will use are the pinned ones.
rustc --version
cargo nextest --version
cargo llvm-cov --version
cargo fetch --locked --offline
printf 'setup-codex: Rust %s, cargo-nextest %s, cargo-llvm-cov %s ready\n' "$toolchain" "$nextest" "$llvm_cov"
