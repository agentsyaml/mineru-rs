#!/usr/bin/env python3
"""Early warning for public functions that expose a less visible local type.

Compiler `private_interfaces` errors are reported only where the file is
compiled. For code guarded behind `#[cfg(windows)]` that means a macOS or Linux
run says nothing about it, so the same class of error reaches CI only on Windows.

This check is textual and platform independent. Rules, and their limits:

1. A `fn` declared `pub`, `pub(crate)`, or `pub(super)` whose signature mentions a
   struct, enum, or union declared in the same file with lower visibility fails.
2. Only `struct`, `enum`, and `union` count: iterating a private `type` alias over
   a visible type is legal, because callers never name it.
3. Only types declared in the same file are considered; anything imported is out
   of scope (the compiler still checks it wherever the file is built).
4. It reads text, not a real AST: macro-generated items and unusual formatting can
   hide a finding or produce a false positive. Regressions belong in --self-test.

It is an early warning. It does not replace building the file on the platform it
targets, and the Windows CI job stays the only compile evidence for
`#[cfg(windows)]` code.
"""

import argparse
import pathlib
import re
import sys
import tempfile

TYPE_RE = re.compile(
    r"^\s*(?P<vis>pub(?:\s*\((?P<scope>[^)]*)\))?\s+)?"
    r"(?:struct|enum|union)\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)",
    re.MULTILINE,
)
FN_RE = re.compile(
    r"^\s*(?P<vis>pub(?:\s*\((?P<scope>[^)]*)\))?\s+)?"
    r"(?:async\s+|const\s+|unsafe\s+)*fn\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)",
    re.MULTILINE,
)
LEVELS = {0: "private", 1: "pub(super)", 2: "pub(crate)", 3: "pub"}


def visibility(vis, scope):
    """0 private, 1 pub(super), 2 pub(crate) or pub(in crate::...), 3 pub."""
    if not vis:
        return 0
    if scope is None:
        return 3
    scope = scope.strip()
    if scope == "crate" or scope.startswith("in crate"):
        return 2
    return 1


def signature(text, start):
    """Text after the function name up to the body brace or signature semicolon."""
    depth = 0
    limit = min(len(text), start + 4000)
    for index in range(start, limit):
        char = text[index]
        if char in "<([":
            depth += 1
        elif char in ">)]":
            depth = max(0, depth - 1)
        elif char in "{" and depth == 0:
            return text[start:index]
        elif char == ";" and depth == 0:
            return text[start:index]
    return text[start:limit]


def check_text(label, text):
    types = {}
    for match in TYPE_RE.finditer(text):
        types[match.group("name")] = (
            visibility(match.group("vis"), match.group("scope")),
            text.count("\n", 0, match.start()) + 1,
        )
    if not types:
        return []
    problems = []
    for match in FN_RE.finditer(text):
        level = visibility(match.group("vis"), match.group("scope"))
        if level == 0:
            continue
        body = signature(text, match.end())
        line = text.count("\n", 0, match.start()) + 1
        for name, (type_level, type_line) in sorted(types.items()):
            if type_level >= level:
                continue
            if re.search(r"\b%s\b" % re.escape(name), body):
                problems.append(
                    "%s:%d: fn %s is %s but its signature exposes %s (%s) declared at line %d"
                    % (
                        label,
                        line,
                        match.group("name"),
                        LEVELS[level],
                        name,
                        LEVELS[type_level],
                        type_line,
                    )
                )
    return problems


def check_file(path):
    return check_text(str(path), path.read_text())


def self_test():
    cases = [
        (
            "private struct behind pub(super) fn",
            "struct Job(u32);\npub(super) fn containment() -> Result<Job, ()> { todo!() }\n",
            True,
        ),
        (
            "same visibility",
            "pub(super) struct Job(u32);\npub(super) fn containment() -> Result<Joint, ()> { todo!() }\n".replace(
                "Joint", "Job"
            ),
            False,
        ),
        (
            "private type alias is legal",
            "type Failure = (String, bool);\npub(crate) fn publish() -> Result<(), Failure> { todo!() }\n",
            False,
        ),
        (
            "private fn is not an interface",
            "struct Job(u32);\nfn containment() -> Job { todo!() }\n",
            False,
        ),
        (
            "parameter position counts",
            "enum Mode { A }\npub fn run(mode: Mode) {}\n",
            True,
        ),
        (
            "wider function is fine",
            "pub(crate) struct Mode(u8);\npub(super) fn run(mode: Mode) {}\n",
            False,
        ),
    ]
    with tempfile.TemporaryDirectory() as directory:
        root = pathlib.Path(directory)
        for index, (label, source, expected) in enumerate(cases):
            path = root / ("case%d.rs" % index)
            path.write_text(source)
            found = bool(check_file(path))
            if found != expected:
                raise AssertionError("%s: expected %r, got %r" % (label, expected, found))
    print("self-test: 6 cases ok")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="*", type=pathlib.Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    roots = args.paths or [pathlib.Path("src")]
    files = []
    for root in roots:
        files.extend([root] if root.is_file() else sorted(root.rglob("*.rs")))
    problems = [problem for path in files for problem in check_file(path)]
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
