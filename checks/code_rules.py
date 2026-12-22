import collections
import pathlib
import re
import sys
import tomllib

ROOT = pathlib.Path(__file__).resolve().parents[1]
MAX_SOURCE_LINES = 620

STRING_CONST_RE = re.compile(
    r'pub(?:\((?:crate|super)\))?\s+const\s+([A-Z0-9_]+)\s*:\s*&str\s*=\s*"([^"]+)"'
)


def check_rust_rules():
    violations = []
    for crate in ("protocol", "core", "tui", "host-server"):
        src_dir = ROOT / crate / "src"
        if not src_dir.exists():
            continue
        for path in sorted(src_dir.rglob("*.rs")):
            lines = path.read_text(encoding="utf-8").splitlines()
            if len(lines) > MAX_SOURCE_LINES:
                violations.append(f"{path.relative_to(ROOT)}: {len(lines)} lines exceeds {MAX_SOURCE_LINES}")
            for number, line in enumerate(lines, 1):
                stripped = line.strip()
                if stripped.startswith("//") or stripped.startswith("/*"):
                    violations.append(f"{path.relative_to(ROOT)}:{number}: Rust comment forbidden")
                if "#[cfg(test)]" in stripped or "#[test]" in stripped:
                    violations.append(f"{path.relative_to(ROOT)}:{number}: unit test forbidden")
    return violations


def check_frontend_size():
    violations = []
    for folder in (ROOT / "web" / "src", ROOT / "desktop"):
        if not folder.exists():
            continue
        for path in sorted(folder.rglob("*")):
            if path.suffix not in (".ts", ".tsx", ".cjs", ".js"):
                continue
            if "checks" in path.parts or "dist" in path.parts or "node_modules" in path.parts:
                continue
            lines = path.read_text(encoding="utf-8").splitlines()
            if len(lines) > MAX_SOURCE_LINES:
                violations.append(f"{path.relative_to(ROOT)}: {len(lines)} lines exceeds {MAX_SOURCE_LINES}")
    return violations


def is_strings_file(path):
    return (
        path.name == "strings.rs"
        or path.name.endswith("_strings.rs")
        or path.parent.name == "strings"
    )


def check_locale_keys():
    violations = []
    for crate in ("protocol", "core", "tui", "host-server"):
        src_dir = ROOT / crate / "src"
        locales_dir = ROOT / crate / "locales" / "en"
        if not src_dir.exists() or not locales_dir.exists():
            continue
        defined = {}
        for toml_path in sorted(locales_dir.glob("*.toml")):
            for key in tomllib.loads(toml_path.read_text(encoding="utf-8")):
                if key.startswith("_"):
                    continue
                if key in defined:
                    violations.append(
                        f"{toml_path.relative_to(ROOT)}: locale key '{key}' also defined in {defined[key]}"
                    )
                else:
                    defined[key] = toml_path.name
        strings_files = sorted(path for path in src_dir.rglob("*.rs") if is_strings_file(path))
        key_names = collections.defaultdict(set)
        for path in strings_files:
            for match in STRING_CONST_RE.finditer(path.read_text(encoding="utf-8")):
                name, key = match.groups()
                key_names[key].add(name)
                if key not in defined:
                    violations.append(
                        f"{path.relative_to(ROOT)}: strings constant {name} references missing locale key '{key}'"
                    )
        body = "\n".join(
            path.read_text(encoding="utf-8")
            for path in sorted(src_dir.rglob("*.rs"))
            if path not in strings_files
        )
        for key in sorted(defined):
            names = key_names.get(key, set())
            if not names:
                violations.append(
                    f"{crate}/locales/en/{defined[key]}: locale key '{key}' has no strings constant"
                )
            elif not any(
                re.search(rf"(?<![A-Z0-9_]){re.escape(name)}(?![A-Z0-9_])", body)
                for name in names
            ):
                violations.append(
                    f"{crate}/locales/en/{defined[key]}: locale key '{key}' is never referenced"
                )
    return violations


def main():
    violations = check_rust_rules() + check_frontend_size() + check_locale_keys()
    if violations:
        for item in violations:
            print(item, file=sys.stderr)
        raise SystemExit(1)
    print("code_rules checks passed")


if __name__ == "__main__":
    main()
