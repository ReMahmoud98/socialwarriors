#!/usr/bin/env python3
"""Apply a unified diff by exact context matching, with bounded line-offset recovery.

This is used for the pinned Ruffle patch because the patch contains several hunks
whose line offsets move as earlier hunks are applied. Every old hunk must still
match exactly; no fuzzy or whitespace-discarding edits are made.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path


HUNK_RE = re.compile(
    r"^@@ -(?P<old_start>\d+)(?:,(?P<old_count>\d+))? "
    r"\+(?P<new_start>\d+)(?:,(?P<new_count>\d+))? @@"
)


def parse_patch(patch_text: str) -> list[tuple[str, list[tuple[int, list[str], list[str]]]]]:
    files: list[tuple[str, list[tuple[int, list[str], list[str]]]]] = []
    current_path: str | None = None
    current_hunks: list[tuple[int, list[str], list[str]]] = []
    current_hunk: tuple[int, int, list[str], list[str]] | None = None

    def finish_hunk() -> None:
        nonlocal current_hunk
        if current_hunk is None:
            return
        old_start, new_start, old_lines, new_lines = current_hunk
        files[-1][1].append((old_start, old_lines, new_lines))
        current_hunk = None

    for line_number, line in enumerate(patch_text.splitlines(), 1):
        if line.startswith("diff --git "):
            finish_hunk()
            if current_path is not None:
                files.append((current_path, current_hunks))
            current_path = line.split(" b/", 1)[-1]
            current_hunks = []
            continue

        if line.startswith("@@"):
            finish_hunk()
            match = HUNK_RE.match(line)
            if not match:
                raise ValueError(f"Malformed hunk header at patch line {line_number}: {line}")
            old_start = int(match.group("old_start"))
            old_count = int(match.group("old_count") or 1)
            new_count = int(match.group("new_count") or 1)
            current_hunk = (old_start, int(match.group("new_start")), [], [])
            current_hunk_counts = (old_count, new_count)
            continue

        if current_hunk is None:
            continue
        if line.startswith("\\ No newline at end of file"):
            continue
        if line.startswith(" "):
            current_hunk[2].append(line[1:])
            current_hunk[3].append(line[1:])
        elif line.startswith("-"):
            current_hunk[2].append(line[1:])
        elif line.startswith("+"):
            current_hunk[3].append(line[1:])
        else:
            # File metadata and blank separators are not part of a hunk.
            if line:
                raise ValueError(f"Unexpected patch content at line {line_number}: {line!r}")

        old_count, new_count = current_hunk_counts
        if len(current_hunk[2]) > old_count or len(current_hunk[3]) > new_count:
            raise ValueError(f"Hunk exceeds declared line counts near patch line {line_number}")

    finish_hunk()
    if current_path is not None:
        files.append((current_path, current_hunks))

    if not files or not any(hunks for _, hunks in files):
        raise ValueError("Patch contains no applicable hunks")
    return files


def safe_target(root: Path, relative: str) -> Path:
    target = (root / relative).resolve()
    if root.resolve() not in target.parents:
        raise ValueError(f"Patch path escapes target root: {relative}")
    return target


def apply_patch(root: Path, patch_path: Path) -> int:
    parsed = parse_patch(patch_path.read_text(encoding="utf-8"))
    applied = 0

    for relative_path, hunks in parsed:
        target = safe_target(root, relative_path)
        if not target.is_file():
            raise FileNotFoundError(f"Patch target does not exist: {relative_path}")

        raw = target.read_text(encoding="utf-8")
        had_final_newline = raw.endswith("\n")
        lines = raw.splitlines()
        offset = 0

        for hunk_number, (old_start, old_lines, new_lines) in enumerate(hunks, 1):
            expected = max(0, old_start - 1 + offset)
            low = max(0, expected - 160)
            high = min(len(lines) - len(old_lines), expected + 160)
            matches = [
                index
                for index in range(low, high + 1)
                if lines[index : index + len(old_lines)] == old_lines
            ]

            if not matches:
                preview_start = max(0, expected - 5)
                preview_end = min(len(lines), expected + len(old_lines) + 5)
                actual = "\n".join(lines[preview_start:preview_end])
                wanted = "\n".join(old_lines)
                raise RuntimeError(
                    f"{relative_path}: hunk {hunk_number} did not match exact context "
                    f"near line {expected + 1}.\n"
                    f"Expected:\n{wanted}\nFound nearby:\n{actual}"
                )

            matches.sort(key=lambda index: abs(index - expected))
            if len(matches) > 1 and abs(matches[0] - expected) == abs(matches[1] - expected):
                raise RuntimeError(
                    f"{relative_path}: hunk {hunk_number} has ambiguous exact matches "
                    f"near line {expected + 1}: {matches[:4]}"
                )

            position = matches[0]
            lines[position : position + len(old_lines)] = new_lines
            offset += len(new_lines) - len(old_lines)
            applied += 1
            print(
                f"APPLIED {relative_path} hunk {hunk_number} "
                f"at line {position + 1} (offset {position - expected:+d})"
            )

        output = "\n".join(lines)
        if had_final_newline:
            output += "\n"
        target.write_text(output, encoding="utf-8", newline="\n")

    return applied


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path, help="Ruffle checkout root")
    parser.add_argument("--patch", required=True, type=Path, help="Unified diff file")
    args = parser.parse_args()

    try:
        count = apply_patch(args.root.resolve(), args.patch.resolve())
    except (OSError, ValueError, RuntimeError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1

    print(f"Applied {count} exact-context hunks from {args.patch}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
