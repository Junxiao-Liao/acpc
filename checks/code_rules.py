import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
MAX_SOURCE_LINES = 620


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


def main():
    violations = check_rust_rules() + check_frontend_size()
    if violations:
        for item in violations:
            print(item, file=sys.stderr)
        raise SystemExit(1)
    print("code_rules checks passed")


if __name__ == "__main__":
    main()
