#!/bin/bash
# Build a sample plugin from examples/ and package it as a .mumble_plugin
# bundle (a zip with manifest.xml, following Mumble's bundle rules plus
# Swimble's optional <swimble abi="1"> block).
#
#   scripts/package_plugin_example.sh <hello-swimble|chat-tools|soundboard|all> [--out DIR] [--debug]
#
# * macOS: builds a dylib for every arch in SWIMBLE_ARCHS (default: the
#   native arch; "arm64 x86_64" makes a universal dylib with lipo). The
#   manifest lists it as os="macos" for arch universal (multi-arch builds
#   only), arm64, and x86_64 under both spellings "x64" and "x86_64".
# * Linux: builds a .so for the native arch (os="linux").
# * Rust samples are built from the SDK workspace (rust-core/sdk) with
#   --locked; the C sample with $CC (default cc).
# * --debug builds unoptimized (faster; used by the tests).
#
# The bundle is written to DIR (default build/plugins) as <example>.mumble_plugin
# and its path is printed on the last line of output. The same bundle loads
# in stock Mumble 1.5+ (which ignores the <swimble> block and the extension
# exports) and in Swimble.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
CARGO="${CARGO:-cargo}"
CC="${CC:-cc}"

usage() {
  echo "usage: $0 <hello-swimble|chat-tools|soundboard|all> [--out DIR] [--debug]" >&2
  exit 2
}

[[ $# -ge 1 ]] || usage
EXAMPLE="$1"
shift
OUT_DIR="${REPO_ROOT}/build/plugins"
PROFILE="release"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) [[ $# -ge 2 ]] || usage; OUT_DIR="$2"; shift 2 ;;
    --debug) PROFILE="debug"; shift ;;
    *) usage ;;
  esac
done

mkdir -p "${OUT_DIR}"
OUT_DIR="$(cd "${OUT_DIR}" && pwd)"

if [[ "${EXAMPLE}" == "all" ]]; then
  args=(--out "${OUT_DIR}")
  [[ "${PROFILE}" == "debug" ]] && args+=(--debug)
  for e in hello-swimble chat-tools soundboard; do
    "$0" "$e" "${args[@]}"
  done
  exit 0
fi

case "$(uname -s)" in
  Darwin) OS="macos"; EXT="dylib" ;;
  Linux) OS="linux"; EXT="so" ;;
  *) echo "Unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac

native_arch() {
  case "$(uname -m)" in
    arm64|aarch64) echo "arm64" ;;
    x86_64|amd64) echo "x86_64" ;;
    *) uname -m ;;
  esac
}

if [[ "${OS}" == "macos" ]]; then
  read -r -a ARCHS <<< "${SWIMBLE_ARCHS:-$(native_arch)}"
  export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-26.0}"
else
  ARCHS=("$(native_arch)")
fi

# Manifest arch spellings for one built arch. Stock Mumble matches
# (MUMBLE_TARGET_OS, MUMBLE_TARGET_ARCH) by exact string: its build reports
# x86_64 as "x64" when the compiler detects the arch, but as "x86_64" when
# CMAKE_OSX_ARCHITECTURES is set (macOS). So x86_64 gets one entry per
# spelling, all naming the same library; Swimble normalizes synonyms.
manifest_archs() {
  case "$1" in
    x86_64) echo "x64 x86_64" ;;
    *) echo "$1" ;;
  esac
}

rust_triple_for() {
  case "$1" in
    arm64) echo "aarch64-apple-darwin" ;;
    x86_64) echo "x86_64-apple-darwin" ;;
    *) echo "Unsupported architecture: $1" >&2; exit 1 ;;
  esac
}

# Per-example metadata: bundle name, version, library stem, capabilities
# (manifest <permission> names) and services used (<service min="1">).
case "${EXAMPLE}" in
  hello-swimble)
    NAME="Hello Swimble"; VERSION="1.0.0"; STEM="hello_swimble"
    PERMISSIONS="ui overlay"
    SERVICES="swimble.ui swimble.overlay swimble.connections"
    ;;
  chat-tools)
    NAME="Chat Tools"; VERSION="1.0.0"; STEM="chat_tools"
    PERMISSIONS="ui chat_write chat_filter notify"
    SERVICES="swimble.ui swimble.chat swimble.settings swimble.timers swimble.notify"
    ;;
  soundboard)
    NAME="Soundboard"; VERSION="1.0.0"; STEM="soundboard"
    PERMISSIONS="ui shortcuts audio_source audio_transmit"
    SERVICES="swimble.ui swimble.audio swimble.shortcuts swimble.settings swimble.timers"
    ;;
  *) usage ;;
esac

LIB="lib${STEM}.${EXT}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/swimble-package.XXXXXX")"
trap 'rm -rf "${WORK}"' EXIT
STAGE="${WORK}/bundle"
mkdir -p "${STAGE}" "${OUT_DIR}"

# -- build -----------------------------------------------------------------
SLICES=()
for arch in "${ARCHS[@]}"; do
  slice="${WORK}/${arch}/${LIB}"
  mkdir -p "$(dirname "${slice}")"
  if [[ "${EXAMPLE}" == "hello-swimble" ]]; then
    echo "==> Compiling ${EXAMPLE} (${arch})" >&2
    cflags=(-std=c11 -Wall -Wextra -Werror -fPIC -fvisibility=hidden
            -I "${REPO_ROOT}/rust-core/native" -I "${REPO_ROOT}/rust-core/include")
    if [[ "${PROFILE}" == "release" ]]; then cflags+=(-O2); else cflags+=(-O0 -g); fi
    if [[ "${OS}" == "macos" ]]; then
      cflags+=(-dynamiclib -arch "${arch}" -install_name "@rpath/${LIB}")
    else
      cflags+=(-shared)
    fi
    "${CC}" "${cflags[@]}" "${REPO_ROOT}/examples/hello-swimble/hello_swimble.c" -o "${slice}"
  else
    echo "==> Building ${EXAMPLE} (${arch}, ${PROFILE})" >&2
    cargo_args=(build --manifest-path "${REPO_ROOT}/rust-core/sdk/Cargo.toml" --locked -p "${EXAMPLE}")
    [[ "${PROFILE}" == "release" ]] && cargo_args+=(--release)
    target_dir="${REPO_ROOT}/rust-core/sdk/target"
    if [[ "${OS}" == "macos" ]]; then
      triple="$(rust_triple_for "${arch}")"
      if command -v rustup >/dev/null 2>&1; then
        rustup target add "${triple}" >/dev/null 2>&1 || true
      fi
      cargo_args+=(--target "${triple}")
      built="${target_dir}/${triple}/${PROFILE}/${LIB}"
    else
      built="${target_dir}/${PROFILE}/${LIB}"
    fi
    "${CARGO}" "${cargo_args[@]}" >&2
    cp "${built}" "${slice}"
  fi
  SLICES+=("${slice}")
done

if [[ ${#SLICES[@]} -gt 1 ]]; then
  lipo -create "${SLICES[@]}" -output "${STAGE}/${LIB}"
else
  cp "${SLICES[0]}" "${STAGE}/${LIB}"
fi

# -- manifest ----------------------------------------------------------------
{
  echo '<?xml version="1.0" encoding="UTF-8"?>'
  echo '<bundle version="1.0.0">'
  echo '  <assets>'
  if [[ ${#ARCHS[@]} -gt 1 ]]; then
    echo "    <plugin os=\"${OS}\" arch=\"universal\">${LIB}</plugin>"
  fi
  for arch in "${ARCHS[@]}"; do
    for spelling in $(manifest_archs "${arch}"); do
      echo "    <plugin os=\"${OS}\" arch=\"${spelling}\">${LIB}</plugin>"
    done
  done
  echo '  </assets>'
  echo "  <name>${NAME}</name>"
  echo "  <version>${VERSION}</version>"
  echo '  <swimble abi="1">'
  for p in ${PERMISSIONS}; do
    echo "    <permission>${p}</permission>"
  done
  for s in ${SERVICES}; do
    echo "    <service min=\"1\">${s}</service>"
  done
  echo '  </swimble>'
  echo '</bundle>'
} > "${STAGE}/manifest.xml"

# -- zip -----------------------------------------------------------------------
BUNDLE="${OUT_DIR}/${EXAMPLE}.mumble_plugin"
rm -f "${BUNDLE}"
if command -v zip >/dev/null 2>&1; then
  (cd "${STAGE}" && zip -q -X "${BUNDLE}" manifest.xml "${LIB}")
else
  python3 - "${STAGE}" "${BUNDLE}" manifest.xml "${LIB}" <<'PY'
import sys, zipfile, os
stage, out, *names = sys.argv[1:]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for n in names:
        z.write(os.path.join(stage, n), n)
PY
fi
echo "==> ${BUNDLE}" >&2
echo "${BUNDLE}"
