#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Reapply PureCAD's name and identity to the files SolidCraft owns that say its name: packaging,
installers, platform metadata, release workflows and update scripts.

Run it after merging a SolidCraft update (docs/upstream.md), from the repository root:

    python3 scripts/rebrand.py          # rewrite the files
    python3 scripts/rebrand.py --check  # list what would change; exit 1 if anything would

It is idempotent: a second run changes nothing. Source code is not rewritten here; PureCAD's code
changes are ordinary commits and merge as such. Internal names stay SolidCraft's on purpose: crate
names (solidcraft-*), Rust paths (solidcraft_*), source folders (apps/solidcraft*), SOLIDCRAFT_*
environment variables, the design format tag and the web app's package name.
"""
import re
import sys
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "github.com/TonyM4119/PureCAD"

# The files this script owns. Globs are relative to the repository root.
FILES = [
    "assets/platforms/**/*",
    "packaging/**/*",
    "flake.nix",
    "apps/solidcraft-web/index.html",
    "apps/solidcraft-web/manifest.webmanifest",
    "scripts/update-solidcraft.sh",
    "scripts/update-solidcraft.ps1",
    "scripts/update-purecad.sh",
    "scripts/update-purecad.ps1",
    ".github/workflows/release.yml",
    ".github/workflows/test-build.yml",
    ".github/workflows/test-build-comment.yml",
    ".github/workflows/packaging-lint.yml",
    ".github/workflows/snap-store.yml",
    ".github/workflows/winget.yml",
    ".github/workflows/docker.yml",
    # test ids name the renamed crates (purecad-cli, the purecad binary)
    "tests/KNOWN_FAILING_TESTS",
    "tests/QUARANTINED_TESTS",
    # the Windows start-up checks look for the purecad.exe process, its window and its settings
    "tools/windows-startup-smoke.ps1",
    "tools/windows-resize-smoke.ps1",
]
# Code and test settings that name the CLI's package or binaries (purecad-cli, purecad-cli-bundle).
# Only that name is rewritten here: they are SolidCraft's otherwise. A SolidCraft update that names
# solidcraft-cli in them (Windows link options, nextest filters) fails PureCAD's build until it is.
CLI_NAME_FILES = [
    "apps/*/build.rs",
    "crates/*/build.rs",
    ".config/nextest.toml",
]
# Not the source folder (apps/solidcraft-cli/, ../solidcraft-cli/), which keeps its name.
CLI_NAME = re.compile(r"(?<![\w/.-])solidcraft-cli(?![\w-]*/)")

TEXT = {".sh", ".ps1", ".py", ".yml", ".yaml", ".xml", ".in", ".desktop", ".wxs", ".wxi", ".wxl", ".plist",
        ".mobileconfig", ".json", ".webmanifest", ".html", ".js", ".css", ".nix", ".txt", ".conf", ".admx",
        ".adml", ".reg", ".md", ""}

# Spans kept as they are, swapped out before the renames and back after.
KEEP = [
    r"apps/solidcraft[\w-]*",
    r"solidcraft_[\w]+",
    r"SOLIDCRAFT_[A-Z0-9_]*",
    # crate names (solidcraft-engine, solidcraft-web, ...): added by crate_names()
    r"solidcraft/\d+",  # the design format tag
    r"tangency-labs/solidcore[\w./-]*",
    # browser storage keys the web app's Rust code also reads and writes (src/main.rs)
    r"solidcraft\.loading-tone",
]

RENAMES = [
    (r"(?:https?://)?(?:[\w-]+\.)*solidcraft\.io(?:/[\w./#-]*)?", f"https://{REPO}"),
    (r"io\\\.tangencylabs\\\.solidcraft", r"io\\.github\\.tonym4119\\.purecad"),
    (r"io\.tangencylabs\.solidcraft", "io.github.tonym4119.purecad"),
    (r"https?://(?:www\.)?github\.com/(?:bherbruck|tangency-labs)/solidcraft(?![\w-])", f"https://{REPO}"),
    (r"(?:www\.)?github\.com/(?:bherbruck|tangency-labs)/solidcraft(?![\w-])", REPO),
    (r"(?:bherbruck|tangency-labs)/solidcraft(?![\w-])", "TonyM4119/PureCAD"),
    (r"https?://docs\.solidcraft\.io/?", f"https://{REPO}#readme"),
    (r"https?://(?:www\.)?solidcraft\.io/?", f"https://{REPO}"),
    (r"SolidCraft", "PureCAD"),
    (r"Solidcraft", "Purecad"),
    (r"solidcraft-cli", "purecad-cli"),
    (r"solidcraft", "purecad"),
    # Prose about the design file: PureCAD's is .pcad.
    (r"(?<![\w\"*])\.sc(?=[\s`),.;:])", ".pcad"),
]

# Files renamed with the names inside them (old path, new path).
MOVES = [
    ("assets/platforms/windows/solidcraft.wxs", "assets/platforms/windows/purecad.wxs"),
    ("assets/platforms/windows/solidcraft.en-us.wxl", "assets/platforms/windows/purecad.en-us.wxl"),
    ("assets/icons/app/windows/exports/solidcraft.ico", "assets/icons/app/windows/exports/purecad.ico"),
    ("assets/icons/app/windows/exports/solidcraft-executable.ico", "assets/icons/app/windows/exports/purecad-executable.ico"),
    ("packaging/macos/policies/solidcraft.mobileconfig", "packaging/macos/policies/purecad.mobileconfig"),
]

# Design file associations: PureCAD owns .pcad, not SolidCraft's .sc.
EXTENSION_FIXES = [
    (r'(<Extension Id=")sc(")', r"\1pcad\2"),
    (r'(<glob pattern="\*\.)sc(")', r"\1pcad\2"),
    (r"(<string>)sc(</string>)", r"\1pcad\2"),
    # "Open with" lists PureCAD's .pcad, and SolidCraft's .solidcraft, which it still opens.
    (r'(SupportedTypes" Name=")\.sc(")', r"\1.pcad\2"),
    (r'(SupportedTypes" Name=")\.purecad(")', r"\1.solidcraft\2"),
    # The installer check looks for the association PureCAD's installer writes.
    (r"(Classes\\)\.sc(')", r"\1.pcad\2"),
]


def crate_names() -> list[str]:
    """The workspace's solidcraft-* crates, longest first, which keep their names."""
    names = set()
    for manifest in ROOT.glob("**/Cargo.toml"):
        if any(part in {"target", "vendor", ".git"} for part in manifest.parts):
            continue
        m = re.search(r'^name = "(solidcraft-[\w-]+)"', manifest.read_text(encoding="utf-8"), re.M)
        if m:
            names.add(m.group(1))
    return sorted(names, key=len, reverse=True)


def new_guid(old: str) -> str:
    """A fixed new GUID for each of SolidCraft's: PureCAD installs never take SolidCraft's place."""
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"purecad:{old.upper()}")).upper()


def rebrand(text: str, path: Path) -> str:
    kept: list[str] = []

    def keep(m: re.Match) -> str:
        kept.append(m.group(0))
        return f"\x00{len(kept) - 1}\x00"

    for pattern in KEEP + [re.escape(n) + r"(?![\w-])" for n in CRATES]:
        text = re.sub(pattern, keep, text)
    for pattern, replacement in RENAMES:
        text = re.sub(pattern, replacement, text)
    text = re.sub(r"\x00(\d+)\x00", lambda m: kept[int(m.group(1))], text)
    if path.suffix in {".wxs", ".wxi", ".xml", ".plist", ".in", ".ps1"}:
        for pattern, replacement in EXTENSION_FIXES:
            text = re.sub(pattern, replacement, text)
    if path.suffix in {".wxs", ".wxi"}:
        # SolidCraft's GUIDs are random (version 4); PureCAD's are made from them by name (version 5),
        # so a second run, or a merge that kept them, leaves PureCAD's alone.
        text = re.sub(
            r'((?:UpgradeCode|Guid)=")([0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-([0-9A-Fa-f])[0-9A-Fa-f]{3}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12})(")',
            lambda m: m.group(1) + (m.group(2) if m.group(3) == "5" else new_guid(m.group(2))) + m.group(4),
            text,
        )
    return text


def owned() -> list[Path]:
    seen = []
    for pattern in FILES:
        for path in sorted(ROOT.glob(pattern)):
            # The Python package keeps its PyPI name.
            if path.is_relative_to(ROOT / "packaging/python"):
                continue
            if path.is_file() and path.suffix in TEXT and path not in seen:
                seen.append(path)
    return seen


CRATES: list[str] = []


def main() -> int:
    CRATES.extend(crate_names())
    check = "--check" in sys.argv[1:]
    moved = []
    for path in owned():
        if "solidcraft" in path.name and not any(path.name.startswith(n) for n in CRATES):
            new = path.with_name(path.name.replace("solidcraft", "purecad"))
            rel = (str(path.relative_to(ROOT)), str(new.relative_to(ROOT)))
            if rel not in MOVES:
                MOVES.append(rel)
    for old, new in MOVES:
        if (ROOT / old).exists() and not (ROOT / new).exists():
            moved.append(f"{old} -> {new}")
            if not check:
                (ROOT / old).rename(ROOT / new)
    changed = []
    for path in owned():
        try:
            old = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        new = rebrand(old, path)
        if new != old:
            changed.append(path.relative_to(ROOT))
            if not check:
                path.write_text(new, encoding="utf-8")
    for pattern in CLI_NAME_FILES:
        for path in sorted(ROOT.glob(pattern)):
            if not path.is_file() or path in owned():
                continue
            old = path.read_text(encoding="utf-8")
            new = CLI_NAME.sub("purecad-cli", old)
            if new != old:
                changed.append(path.relative_to(ROOT))
                if not check:
                    path.write_text(new, encoding="utf-8")
    for line in moved:
        print(("would move " if check else "moved ") + line)
    for path in changed:
        print(("would change " if check else "changed ") + str(path))
    return 1 if check and (changed or moved) else 0


if __name__ == "__main__":
    sys.exit(main())
