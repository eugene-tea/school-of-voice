#!/usr/bin/env python3
"""Writes the notices of the open-source code built into the app: every crate the binary
is linked from, with its name, version, authors, licence and the licence files it ships.

Their licences ask that the notice goes wherever the binary goes (the BSD of Opus and Ogg,
the MIT of most crates, the Apache licence's NOTICE), so `scripts/bundle.sh` puts the file
into the app's Resources. It is made from `Cargo.lock` at each bundle and is never out of
step with what was linked.

The engines and their models are not in it: they are no part of the app, and come to a
person's Mac from their own publishers with their own licences.

    scripts/licenses.py FILE     writes the notices into FILE
"""

import json
import pathlib
import subprocess
import sys

TARGET = "aarch64-apple-darwin"
APP = "school-of-voice"
# The files a crate says its terms in, by how their names begin.
NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE", "PATENTS")
RULE = "=" * 78

# The MIT licence, for a package that names it and ships no copy of it: the licence asks
# for its notice and these words to go with every copy.
MIT = """Copyright (c) {holders}

Permission is hereby granted, free of charge, to any person obtaining a copy of this
software and associated documentation files (the "Software"), to deal in the Software
without restriction, including without limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE."""


def linked(metadata):
    """The packages the app's binary is built from: what it depends on to run, and what
    those do, without what only tests or build scripts use."""
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    ours = set(metadata["workspace_members"])
    root = next(id for id in ours if packages[id]["name"] == APP)
    seen, todo = set(), [root]
    while todo:
        id = todo.pop()
        if id in seen:
            continue
        seen.add(id)
        for dep in nodes[id]["deps"]:
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    theirs = [packages[id] for id in seen if id not in ours]
    return sorted(theirs, key=lambda package: (package["name"].lower(), package["version"]))


def terms(package):
    """The licence files a crate ships, as (name, text), by name. Not only at its top: a
    crate carries the terms of what it took from elsewhere beside that part (the Unicode
    tables of `regex-syntax`, in its `src`)."""
    folder = pathlib.Path(package["manifest_path"]).parent
    # Under the top, only what is plainly a notice: a source file may be named for copying too.
    plain = lambda file: file.parent == folder or file.suffix.lower() in ("", ".md", ".txt")
    files = [file for file in folder.rglob("*") if file.is_file() and file.name.upper().startswith(NAMES) and plain(file)]
    named = sorted((str(file.relative_to(folder)), file) for file in files)
    return [(name, file.read_text(encoding="utf-8", errors="replace").strip()) for name, file in named]


# What Install downloads, said where the notices are read. None of it is in the app: this
# is credit, and where each part's own terms are found.
ENGINES = """The speech engines are not part of School of Voice. When you choose Install, they come
to your Mac from their own publishers, under their own licences:

  faster-whisper (MIT) and CTranslate2 (MIT), with OpenAI's Whisper model large-v3-turbo
  (MIT), in the copy converted for faster-whisper.
  https://github.com/SYSTRAN/faster-whisper

  Pronunciada (its code Apache-2.0). It listens with Ciada (Apache-2.0,
  https://github.com/moglearn/ciada) and an addition of its own, made from the ZIPA phone
  recognition model by Zhu et al. (CC BY 4.0). Its dictionaries keep their own licences: CMUdict for English (Carnegie Mellon University, BSD-style),
  ipa-dict for German, French and Spanish (MIT), and for Italian, Portuguese and Russian
  data derived from Wiktionary (Wiktionary contributors, CC BY-SA 4.0).
  https://github.com/moglearn/Pronunciada

  OpenPronounce (AGPL-3.0-or-later), only when you choose it, with the wav2vec2 model it
  recognises sounds with (Apache-2.0). It is never built into the app or shipped with it,
  and runs as a program of its own.
  https://github.com/OpenPronounce/OpenPronounce

The Python packages each of them depends on are named, with their versions, in the lock
files of the app's source (scoring/uv.lock, scoring/openpronounce/uv.lock)."""


# The app's own terms, in short: the whole text is long, and stands at the end, after the
# notices this file is opened for.
OWN = """Copyright (c) 2026 Eugene T

School of Voice is free software: you can redistribute it and/or modify it under the terms
of the GNU General Public License as published by the Free Software Foundation, either
version 3 of the License, or (at your option) any later version.

It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without
even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.

The licence is given in full at the end of this file. The source code:
https://github.com/eugene-tea/school-of-voice"""


def notices(packages, own):
    out = [
        "School of Voice",
        RULE,
        OWN,
        "",
        RULE,
        "",
        ENGINES,
        "",
        RULE,
        "",
        "School of Voice is built with the open-source software listed here.",
        "Each part is under its own licence, given below with its notices.",
        "",
        "  The Rust standard library, (c) The Rust Project Contributors (MIT OR Apache-2.0)",
        "  https://github.com/rust-lang/rust",
        "",
        f"and {len(packages)} packages:",
        "",
    ]
    out += [f"  {package['name']} {package['version']} ({package['license'] or 'see its files'})" for package in packages]
    bare = []
    for package in packages:
        out += ["", RULE, f"{package['name']} {package['version']}", RULE]
        if package["authors"]:
            out.append("By " + ", ".join(package["authors"]))
        if package["repository"]:
            out.append(package["repository"])
        out.append(f"Licence: {package['license'] or 'see below'}")
        files = terms(package)
        if not files:
            # Of the licences such a package offers, the MIT one is taken.
            if "MIT" not in (package["license"] or ""):
                raise SystemExit(f"error: {package['name']} ships no licence file and does not offer the MIT licence")
            bare.append(package)
            holders = ", ".join(package["authors"]) or f"the {package['name']} authors"
            files = [("MIT licence, which the package names and ships no copy of", MIT.format(holders=holders))]
        for name, text in files:
            out += ["", f"--- {name} ---", "", text]
    out += ["", RULE, "School of Voice: the GNU General Public License", RULE, "", own.strip("\n")]
    return "\n".join(out) + "\n", bare


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    root = pathlib.Path(__file__).resolve().parent.parent
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
            cwd=root,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )
    packages = linked(metadata)
    text, bare = notices(packages, (root / "LICENSE").read_text(encoding="utf-8"))
    pathlib.Path(sys.argv[1]).write_text(text, encoding="utf-8")
    print(f"{sys.argv[1]}: {len(packages)} packages, {len(bare)} by the name of their licence alone")


if __name__ == "__main__":
    main()
