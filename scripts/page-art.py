#!/usr/bin/env python3
"""The picture at the top of the info page (docs/index.html): the app icon's mark, the
sound of "th" between a dictionary's slashes, set in pronunciation symbols.

The measures are the icon's own (app/macos/src/icon.rs). The ring of the theta is filled
with the name of the app as a dictionary would write it, the bars in it with level marks,
and the slashes with slashes. It is written as SVG text, each symbol placed by its own x:
a font that has no glyph for one of them borrows it from another, of another width, and
a plain run of text would then lose its columns.

    scripts/page-art.py          rewrites the picture in docs/index.html, between its marks
    scripts/page-art.py --print  prints it
"""

import math
import pathlib
import sys

# The icon's measures, in its own units (a square of 1024, y down).
MARK = (512.0, 512.0)
SLASH = (297.0, 90.0)
SLASH_SPAN = (325.0, 699.0)
SLASH_WIDTH = 27.0
OUTER = (155.0, 202.0)
INNER = (95.0, 175.0)
BAR_WIDTH = 21.0
BAR_PITCH = 34.0
BAR_HEIGHTS = (50.0, 108.0, 140.0, 81.0, 45.0)

# The grid: its columns, and a cell's size on the page (a monospaced letter's box).
COLUMNS = 92
CELL = (7.0, 12.0)
# What of the icon the picture shows.
LEFT, RIGHT = MARK[0] - SLASH[0] - 34.0, MARK[0] + SLASH[0] + 34.0
TOP, BOTTOM = 296.0, 728.0

# "school of voice", as a dictionary writes it.
NAME = "skuːləvvɔɪs"
SAMPLES = 4

START, END = "<!-- art: scripts/page-art.py -->", "<!-- /art -->"


def in_ring(x, y):
    dx, dy = x - MARK[0], y - MARK[1]
    outer = (dx / OUTER[0]) ** 2 + (dy / OUTER[1]) ** 2 <= 1.0
    inner = (dx / INNER[0]) ** 2 + (dy / INNER[1]) ** 2 <= 1.0
    return outer and not inner


def in_bar(x, y):
    for index, height in enumerate(BAR_HEIGHTS):
        middle = MARK[0] + (index - 2) * BAR_PITCH
        if abs(x - middle) <= BAR_WIDTH / 2 and abs(y - MARK[1]) <= height / 2:
            return True
    return False


def in_slash(x, y):
    top, foot = SLASH_SPAN
    if not top <= y <= foot:
        return False
    lean = SLASH[1] * (foot - y) / (foot - top)
    left = MARK[0] - SLASH[0] + lean
    right = MARK[0] + SLASH[0] - SLASH[1] + lean
    return abs(x - left) <= SLASH_WIDTH / 2 or abs(x - right) <= SLASH_WIDTH / 2


def cover(shape, column, row, cell_w, cell_h):
    """How much of a cell a shape fills, from none to all of it."""
    hits = 0
    for i in range(SAMPLES):
        for j in range(SAMPLES):
            x = LEFT + (column + (i + 0.5) / SAMPLES) * cell_w
            y = TOP + (row + (j + 0.5) / SAMPLES) * cell_h
            hits += shape(x, y)
    return hits / SAMPLES**2


def picture():
    cell_w = (RIGHT - LEFT) / COLUMNS
    cell_h = cell_w * CELL[1] / CELL[0]
    rows = math.ceil((BOTTOM - TOP) / cell_h)
    lines, said = [], 0
    for row in range(rows):
        xs, letters = [], []
        for column in range(COLUMNS):
            ring = cover(in_ring, column, row, cell_w, cell_h)
            bar = cover(in_bar, column, row, cell_w, cell_h)
            slash = cover(in_slash, column, row, cell_w, cell_h)
            if ring >= 0.5:
                letter, said = NAME[said % len(NAME)], said + 1
            elif ring >= 0.2:
                letter = "ˑ"
            elif bar >= 0.4:
                letter = "ǀ"
            elif slash >= 0.3:
                letter = "/"
            else:
                continue
            xs.append(f"{(column + 0.5) * CELL[0]:g}")
            letters.append(letter)
        if letters:
            y = (row + 1) * CELL[1] - 3
            lines.append(f'    <text y="{y:g}" x="{" ".join(xs)}">{"".join(letters)}</text>')
    width, height = COLUMNS * CELL[0], rows * CELL[1]
    label = "The sound of th in think, written between slashes as a dictionary writes a sound, and drawn in pronunciation symbols."
    return "\n".join(
        [
            f'  <svg class="art" viewBox="0 0 {width:g} {height:g}" role="img" aria-label="{label}">',
            *lines,
            "  </svg>",
        ]
    )


def main():
    art = picture()
    if "--print" in sys.argv:
        print(art)
        return
    page = pathlib.Path(__file__).resolve().parent.parent / "docs" / "index.html"
    text = page.read_text(encoding="utf-8")
    before, rest = text.split(START, 1)
    _, after = rest.split(END, 1)
    page.write_text(f"{before}{START}\n{art}\n  {END}{after}", encoding="utf-8")


if __name__ == "__main__":
    main()
