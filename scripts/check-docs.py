#!/usr/bin/env python3
"""Code-to-documentation synchronisation gates.

`docs/dev/guides/workflow.md` requires user-visible surfaces to be
documented in the same change that introduces them. Review discipline alone
did not hold: the CLI reference was missing `--new-window`, the configuration
reference documented a `sort = modified` value the parser rejected, and the
shortcut reference both omitted bound keys and listed a phantom `Ctrl+N` alias.

Each check below derives the surface from the *source* and asserts the
reference documents it (failing closed if the source anchor disappears so a
refactor can never turn a gate into a silent no-op).

Usage: check-docs.py {cli|config|keys|links|tests}
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def fail(message: str) -> None:
    print(f"FAIL: {message}", file=sys.stderr)
    sys.exit(1)


def ok(message: str) -> None:
    print(f"ok: {message}")


# ---------------------------------------------------------------- CLI flags


def documented_cli_flags() -> set[str]:
    """Flags the CLI reference claims the binary accepts."""
    text = read(DOCS / "reference" / "cli.md")
    return set(re.findall(r"`(-{1,2}[a-zA-Z0-9][a-zA-Z0-9-]*)`", text))


def source_cli_flags() -> set[str]:
    """Flags the entrypoint actually parses.

    Derived from the `match argument.as_str()` arms plus the pre-dispatch
    checks, which is where every accepted flag must appear.
    """
    # Flags live in the pure parser; `unknown_options` enumerates every one it
    # recognises, which is the authoritative list.
    text = read(ROOT / "crates" / "arca" / "src" / "cli.rs")
    # Test code uses deliberate non-flags ("-x") to exercise rejection.
    text = text.split("#[cfg(test)]", 1)[0]
    parts = text.split("fn unknown_options", 1)
    if len(parts) != 2:
        fail("could not locate `fn unknown_options` in crates/arca/src/cli.rs")
    body = parts[1].split("\n    }\n", 1)[0]
    flags: set[str] = set(re.findall(r'"(-{1,2}[a-zA-Z0-9][a-zA-Z0-9-]*)"', body))
    # Single-letter forms are matched through `matches!` elsewhere in the file.
    flags.update(re.findall(r'"(-[A-Za-z0-9])"', text))
    if not flags:
        fail("could not derive any CLI flags from crates/arca/src/cli.rs")
    return flags


def check_cli() -> None:
    documented = documented_cli_flags()
    source = source_cli_flags()
    # Help/version are exercised by the shell rather than documented as rows.
    # `--help`/`--version` are the long forms of `-h`/`-V`, documented as such.
    ignorable = {"-h", "-V", "--help", "--version"}
    missing = source - documented - ignorable
    if missing:
        fail(f"CLI flags parsed but undocumented in docs/reference/cli.md: {sorted(missing)}")

    # `--help` is a third copy of the same list. It drifted before (missing
    # -h/-V), so hold it to the same standard as the reference.
    cli_source = read(ROOT / "crates" / "arca" / "src" / "cli.rs")
    usage = cli_source.split("pub const USAGE", 1)
    if len(usage) != 2:
        fail("could not locate `pub const USAGE` in crates/arca/src/cli.rs")
    body = usage[1].split('";', 1)[0]
    undocumented_in_usage = {flag for flag in source if flag not in body}
    if undocumented_in_usage:
        fail(f"--help text omits accepted flags: {sorted(undocumented_in_usage)}")
    stale = documented - source - ignorable
    if stale:
        fail(f"CLI flags documented but not parsed by crates/arca: {sorted(stale)}")
    ok(f"CLI reference matches {len(source - ignorable)} parsed flags")


# ------------------------------------------------------------- config keys


def check_config() -> None:
    source = read(ROOT / "crates" / "arca-engine" / "src" / "config.rs")
    if "fn apply_str" not in source or "fn to_str" not in source:
        fail("could not locate `Config::apply_str`/`to_str` in crates/arca-engine/src/config.rs")
    knob_block = source.split("fn apply_str", 1)[1].split("fn to_str", 1)[0]
    keys = set(re.findall(r'"([a-z_]+)"\s*(?:if|\||=>)', knob_block))
    if not keys:
        fail("could not derive configuration keys from Config::apply_str")

    reference = read(DOCS / "reference" / "configuration.md")
    undocumented = {key for key in keys if f"`{key}`" not in reference}
    if undocumented:
        fail(f"config keys parsed but undocumented: {sorted(undocumented)}")

    # Enum-valued keys: every accepted spelling must be listed. `modified` was
    # documented while the parser rejected it, and vice versa for `mtime`.
    entry = read(ROOT / "crates" / "arca-engine" / "src" / "entry.rs")
    if "pub fn parse" not in entry:
        fail("could not locate `SortKey::parse` in crates/arca-engine/src/entry.rs")
    sort_arms = entry.split("pub fn parse", 1)[1].split("}", 1)[0]
    sort_values = set(re.findall(r'"([a-z]+)"', sort_arms))
    if not sort_values:
        fail("could not derive sort values from SortKey::parse")
    missing = {value for value in sort_values if f"`{value}`" not in reference}
    if missing:
        fail(f"sort values accepted but undocumented: {sorted(missing)}")

    ok(f"configuration reference covers {len(keys)} keys and {len(sort_values)} sort values")


# -------------------------------------------------------- keyboard shortcuts


def source_shortcut_chords(handler: str) -> set[str]:
    """Extract every `Ctrl+<Key>` / `Ctrl+Shift+<Key>` chord from `handle_keys`."""
    chords: set[str] = set()
    # Match `KEY_<LETTER> if shortcut ... =>` arms (which may wrap lines).
    for letter, guard in re.findall(
        r"\bKEY_([A-Z])\s+if\s+([^=]+?)\s*=>", handler, flags=re.DOTALL
    ):
        if "shortcut" not in guard:
            continue
        has_shift = re.search(r"(?<![!])\bshift\b", guard) is not None
        chord = f"Ctrl+Shift+{letter}" if has_shift else f"Ctrl+{letter}"
        chords.add(chord)

    if re.search(r"\bTAB\s+if\s+ctrl\b", handler):
        chords.add("Ctrl+Tab")
        chords.add("Ctrl+Shift+Tab")

    return chords


def documented_shortcut_chords(reference: str) -> set[str]:
    """Extract app-owned `Ctrl+...` keyboard chords from the reference.

    Excludes the `Development Builds` section (shell-owned Optics DevTools
    binding), pointer gestures (`Ctrl+Click`), and numeric range (`Ctrl+1..9`).
    """
    app_section = reference.split("## Development Builds", 1)[0]
    chords: set[str] = set()
    for token in re.findall(r"`(Ctrl\+(?:Shift\+)?(?:[A-Z]|Tab))`", app_section):
        chords.add(token)
    return chords


def check_keys() -> None:
    source = read(ROOT / "crates" / "arca-ui" / "src" / "app" / "input.rs")
    if "fn handle_keys" not in source:
        fail("could not locate `fn handle_keys` in crates/arca-ui/src/app/input.rs")
    handler = source.split("fn handle_keys", 1)[1].split("\n#[cfg(test)]", 1)[0]
    reference = read(DOCS / "reference" / "keyboard-shortcuts.md")

    bound_chords = source_shortcut_chords(handler)
    if len(bound_chords) < 5:
        fail(
            f"derived only {len(bound_chords)} shortcut chord(s) from handle_keys "
            f"({sorted(bound_chords)}); parser likely drifted from app/input.rs"
        )

    doc_chords = documented_shortcut_chords(reference)
    missing_chords = bound_chords - doc_chords
    if missing_chords:
        fail(
            "bound shortcut chords undocumented in docs/reference/keyboard-shortcuts.md: "
            f"{sorted(missing_chords)}"
        )

    stale_chords = doc_chords - bound_chords
    if stale_chords:
        fail(
            "shortcut chords documented in docs/reference/keyboard-shortcuts.md "
            f"but not bound in crates/arca-ui/src/app/input.rs: {sorted(stale_chords)}"
        )

    missing_named: list[str] = []
    # Digit range for tab jumping (`Ctrl+1` … `Ctrl+9`).
    if "(KEY_1..=KEY_9)" in handler and ("`Ctrl+1`" not in reference or "`Ctrl+9`" not in reference):
        missing_named.append("Ctrl+1..9")

    # Named keys and Alt navigation chords handled through `optics_ui::key::*`.
    named = {
        "F2": r"key::F2",
        "F3": r"key::F3",
        "F5": r"key::F5",
        "F11": r"key::F11",
        "Delete": r"key::DELETE\s+if\s+!shortcut",
        "Shift+Delete": r"key::DELETE\s+if\s+shift",
        "Enter": r"key::RETURN",
        "Backspace": r"key::BACKSPACE",
        "Space": r"KEY_SPACE\s+if",
        "Alt+Left Arrow": r"key::LEFT\s+if\s+alt",
        "Alt+Right Arrow": r"key::RIGHT\s+if\s+alt",
        "Alt+Up Arrow": r"key::UP\s+if\s+alt",
    }
    matched_named = 0
    for label, pattern in named.items():
        if re.search(pattern, handler):
            matched_named += 1
            if label not in reference:
                missing_named.append(label)
    if matched_named == 0:
        fail("derived zero named shortcuts from handle_keys; parser drifted from app/input.rs")
    if missing_named:
        fail(
            "bound named shortcuts undocumented in docs/reference/keyboard-shortcuts.md: "
            f"{missing_named}"
        )

    ok(
        f"keyboard reference matches {len(bound_chords)} shortcut chords "
        f"and {matched_named} named/Alt bindings"
    )


# ------------------------------------------------------------- doc links


def check_links() -> None:
    broken: list[tuple[str, str]] = []
    for markdown in list(DOCS.rglob("*.md")) + list(ROOT.glob("*.md")):
        text = read(markdown)
        for match in re.finditer(r"\[[^\]]+\]\(([^)]+)\)", text):
            target = match.group(1).split("#", 1)[0]
            if not target or target.startswith(("http://", "https://", "mailto:")):
                continue
            if not (markdown.parent / target).resolve().exists():
                broken.append((str(markdown.relative_to(ROOT)), target))
    if broken:
        for source, target in broken:
            print(f"  {source} -> {target}", file=sys.stderr)
        fail(f"{len(broken)} unresolved internal documentation link(s)")
    ok("all internal documentation links resolve")


# ----------------------------------------------------------- test locality

# A monolithic `lib.rs::tests` block grows into a thousand-line dumping ground
# where no test sits next to the code it constrains. Cap it and require every
# module with logic to own a `mod tests`.
MAX_ROOT_TESTS = 12


def check_test_locality() -> None:
    crate_src = ROOT / "crates" / "arca-ui" / "src"
    lib = read(crate_src / "lib.rs")
    root_tests = lib.count("#[test]")
    if root_tests > MAX_ROOT_TESTS:
        fail(
            f"crates/arca-ui/src/lib.rs holds {root_tests} tests "
            f"(cap {MAX_ROOT_TESTS}); put each beside the module it constrains"
        )

    # Modules above a size threshold must carry tests of their own.
    exempt = {"lib.rs", "test_support.rs"}
    orphaned = []
    for path in sorted(crate_src.rglob("*.rs")):
        if path.name in exempt:
            continue
        source = read(path)
        if source.count("\n") < 80:
            continue  # too small to demand a suite
        if "#[cfg(test)]" not in source:
            orphaned.append(path.name)
    if orphaned:
        fail(f"modules with logic but no test module: {orphaned}")
    ok(f"test locality: {root_tests} root tests, every substantial module owns its suite")


CHECKS = {
    "cli": check_cli,
    "config": check_config,
    "keys": check_keys,
    "links": check_links,
    "tests": check_test_locality,
}


def main() -> None:
    if len(sys.argv) != 2 or sys.argv[1] not in CHECKS:
        print(f"usage: {sys.argv[0]} {{{'|'.join(CHECKS)}}}", file=sys.stderr)
        sys.exit(2)
    CHECKS[sys.argv[1]]()


if __name__ == "__main__":
    main()
