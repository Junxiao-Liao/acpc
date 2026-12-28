#!/bin/sh

set -eu

REPO="${ACPC_GITHUB_REPO:-Junxiao-Liao/acpc}"
API_BASE="${ACPC_RELEASE_API_URL:-https://api.github.com/repos/$REPO/releases}"
DOWNLOAD_BASE="${ACPC_RELEASE_DOWNLOAD_URL:-https://github.com/$REPO/releases/download}"
VERSION="${ACPC_VERSION:-latest}"
INSTALL_DIR="${ACPC_INSTALL_DIR:-$HOME/.local/bin}"
MODIFY_PATH="ask"
NON_INTERACTIVE="${ACPC_NON_INTERACTIVE:-0}"
TMP_DIR=""
STAGED_BIN=""

usage() {
  cat <<'EOF'
acpc TUI installer (Linux and macOS, no toolchain required)

Usage:
  install.sh [options]

Options:
  --version <tag>   Install a specific release tag (for example 0.0.1-alpha.1); defaults to latest
  --dir <path>      Destination directory for the acpc binary (default: ~/.local/bin)
  --modify-path     Append the install directory to your shell profile if missing
  --no-modify-path  Do not modify your shell profile even when interactive
  -y, --yes         Do not prompt interactively; skip PATH edit unless --modify-path is set
  -h, --help        Show this help message

Environment:
  ACPC_VERSION          Same as --version
  ACPC_INSTALL_DIR      Same as --dir
  ACPC_NON_INTERACTIVE  Set to 1 to skip interactive prompts
EOF
}

cleanup() {
  if [ -n "$STAGED_BIN" ] && [ -e "$STAGED_BIN" ]; then
    rm -f "$STAGED_BIN"
  fi
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

trap cleanup EXIT INT TERM

fail() {
  printf 'acpc install: %s\n' "$1" >&2
  exit 1
}

validate_install_dir() {
  dir="$1"
  [ -n "$dir" ] || fail "install directory must not be empty"
  nl="$(printf '\n_')"
  nl="${nl%_}"
  cr="$(printf '\r')"
  case "$dir" in
    *"$nl"*|*"$cr"*) fail "install directory must not contain newline or carriage return characters" ;;
  esac
}

validate_tag() {
  tag="$1"
  [ -n "$tag" ] || fail "release tag must not be empty"
  case "$tag" in
    -*|.*|*..*|*[!A-Za-z0-9._-]*) fail "invalid release tag: $tag" ;;
  esac
}

validate_url() {
  url="$1"
  case "$url" in
    https://?*)
      URL_SCHEME="https"
      ;;
    http://127.0.0.1:*|http://127.0.0.1/*|http://127.0.0.1|\
    http://localhost:*|http://localhost/*|http://localhost|\
    'http://[::1]:'*|'http://[::1]/'*|'http://[::1]')
      URL_SCHEME="http-local"
      ;;
    *)
      fail "refusing insecure or unsupported URL: $url (HTTPS is required)"
      ;;
  esac
}

parse_args() {
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --version)
        [ "$#" -ge 2 ] || fail "--version requires a tag value"
        VERSION="$2"
        shift 2
        ;;
      --version=*)
        VERSION="${1#--version=}"
        shift
        ;;
      --dir)
        [ "$#" -ge 2 ] || fail "--dir requires a directory path"
        INSTALL_DIR="$2"
        shift 2
        ;;
      --dir=*)
        INSTALL_DIR="${1#--dir=}"
        shift
        ;;
      --modify-path)
        MODIFY_PATH="yes"
        shift
        ;;
      --no-modify-path)
        MODIFY_PATH="no"
        shift
        ;;
      -y|--yes|--non-interactive)
        NON_INTERACTIVE=1
        shift
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        fail "unknown option: $1"
        ;;
    esac
  done
}

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Linux)
      case "$arch" in
        x86_64|amd64) TARGET="x86_64-unknown-linux-gnu" ;;
        aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
        *) fail "unsupported Linux architecture: $arch (only x86_64 and arm64 are published)" ;;
      esac
      ;;
    Darwin)
      case "$arch" in
        arm64|aarch64) TARGET="aarch64-apple-darwin" ;;
        *) fail "unsupported macOS architecture: $arch (only Apple Silicon arm64 is published)" ;;
      esac
      ;;
    *)
      fail "unsupported operating system: $os"
      ;;
  esac
}

fetch_to_file() {
  url="$1"
  dest="$2"
  progress="${3:-0}"
  validate_url "$url"
  show_progress=0
  if [ "$progress" = "1" ] && [ "$NON_INTERACTIVE" != "1" ] && [ -t 2 ] && [ -z "${NO_COLOR+x}" ]; then
    show_progress=1
  fi
  if command -v curl >/dev/null 2>&1; then
    if [ "$URL_SCHEME" = "https" ]; then
      if [ "$show_progress" = "1" ]; then
        curl -fSL --progress-bar --proto '=https' --tlsv1.2 -A 'acpc-installer' "$url" -o "$dest"
      else
        curl -fsSL --proto '=https' --tlsv1.2 -A 'acpc-installer' "$url" -o "$dest"
      fi
    else
      if [ "$show_progress" = "1" ]; then
        curl -fSL --progress-bar -A 'acpc-installer' "$url" -o "$dest"
      else
        curl -fsSL -A 'acpc-installer' "$url" -o "$dest"
      fi
    fi
  elif command -v wget >/dev/null 2>&1; then
    if [ "$show_progress" = "1" ]; then
      wget -q --show-progress -O "$dest" "$url"
    else
      wget -qO "$dest" "$url"
    fi
  else
    fail "curl or wget is required"
  fi
}

resolve_version() {
  if [ "$VERSION" = "latest" ] || [ -z "$VERSION" ]; then
    meta_file="$TMP_DIR/latest.json"
    fetch_to_file "$API_BASE/latest" "$meta_file"
    tag="$(sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$meta_file" | head -n 1)"
    [ -n "$tag" ] || fail "could not determine latest release tag"
    validate_tag "$tag"
    RESOLVED_TAG="$tag"
  else
    validate_tag "$VERSION"
    RESOLVED_TAG="$VERSION"
  fi
}

verify_checksum() {
  sums_file="$1"
  asset_name="$2"
  archive_path="$3"
  expected="$(awk -v name="$asset_name" '{
    file = $2
    sub(/^\*/, "", file)
    sub(/^\.\//, "", file)
    if (file == name) { print tolower($1); exit }
  }' "$sums_file")"
  [ -n "$expected" ] || fail "checksum entry for $asset_name not found in SHA256SUMS.txt"
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum "$archive_path" | awk '{print tolower($1)}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 "$archive_path" | awk '{print tolower($1)}')"
  else
    fail "sha256sum or shasum is required to verify download integrity"
  fi
  [ "$actual" = "$expected" ] || fail "checksum mismatch for $asset_name (expected $expected, got $actual)"
}

maybe_update_path() {
  case ":$PATH:" in
    *":$INSTALL_DIR:"*) return 0 ;;
  esac
  if [ "$MODIFY_PATH" = "no" ]; then
    return 0
  fi
  if [ "$MODIFY_PATH" = "ask" ]; then
    if [ "$NON_INTERACTIVE" = "1" ] || [ ! -r /dev/tty ]; then
      printf 'Add %s to your PATH to run `acpc`.\n' "$INSTALL_DIR"
      return 0
    fi
    printf 'Add %s to your shell profile PATH? [y/N]: ' "$INSTALL_DIR"
    read -r answer </dev/tty || answer=""
    case "$answer" in
      y|Y|yes|YES) ;;
      *) return 0 ;;
    esac
  fi
  shell_name="$(basename "${SHELL:-sh}")"
  case "$shell_name" in
    zsh) profile="$HOME/.zshrc" ;;
    bash) profile="$HOME/.bashrc" ;;
    *) profile="$HOME/.profile" ;;
  esac
  line="export PATH=\"$INSTALL_DIR:\$PATH\""
  if [ ! -f "$profile" ] || ! grep -F "$line" "$profile" >/dev/null 2>&1; then
    printf '\n%s\n' "$line" >> "$profile"
    printf 'Updated %s\n' "$profile"
  fi
}

main() {
  parse_args "$@"
  validate_install_dir "$INSTALL_DIR"
  detect_target

  TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/acpc-install.XXXXXX")"

  printf '[1/4] Resolving release (%s)...\n' "$VERSION"
  resolve_version

  asset="acpc-$TARGET.tar.gz"
  archive_path="$TMP_DIR/$asset"
  sums_path="$TMP_DIR/SHA256SUMS.txt"

  printf '[2/4] Downloading acpc %s (%s)...\n' "$RESOLVED_TAG" "$TARGET"
  fetch_to_file "$DOWNLOAD_BASE/$RESOLVED_TAG/$asset" "$archive_path" 1
  fetch_to_file "$DOWNLOAD_BASE/$RESOLVED_TAG/SHA256SUMS.txt" "$sums_path"

  printf '[3/4] Verifying SHA-256 checksum...\n'
  verify_checksum "$sums_path" "$asset" "$archive_path"

  printf '[4/4] Installing to %s...\n' "$INSTALL_DIR"
  mkdir -p "$INSTALL_DIR"
  tar -xzf "$archive_path" -C "$TMP_DIR"
  [ -f "$TMP_DIR/acpc" ] || fail "release archive did not contain acpc binary"

  STAGED_BIN="$INSTALL_DIR/.acpc.tmp.$$"
  cp "$TMP_DIR/acpc" "$STAGED_BIN"
  chmod 0755 "$STAGED_BIN"
  mv -f "$STAGED_BIN" "$INSTALL_DIR/acpc"
  STAGED_BIN=""

  maybe_update_path
  printf 'Installed acpc %s to %s/acpc\n' "$RESOLVED_TAG" "$INSTALL_DIR"
}

main "$@"
