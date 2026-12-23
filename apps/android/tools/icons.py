#!/usr/bin/env python3
"""Turns the desktop app's Lucide icons into Android vector drawables.

    python3 apps/android/tools/icons.py

Add a name to NAMES and run it again: apps/desktop/assets/icons/<name>.svg
becomes res/drawable/ic_<name>.xml, with dashes as underscores.
"""

import re
import xml.etree.ElementTree as ET
from pathlib import Path

ANDROID = Path(__file__).resolve().parent.parent
SOURCE = ANDROID.parent / "desktop/assets/icons"
TARGET = ANDROID / "app/src/main/res/drawable"

NAMES = """
activity align-center align-left align-right aperture arrow-down arrow-down-to-line
arrow-left arrow-left-right arrow-left-to-line arrow-right arrow-right-to-line arrow-up
arrow-up-down arrow-up-to-line audio-lines audio-waveform blend bold bookmark brush
captions case-upper check chevron-down chevron-left chevron-right chevron-up
chevrons-down-up circle
circle-alert circle-check circle-dot circle-help clapperboard clipboard-paste clock
contrast copy crop diamond diamond-fill diamond-minus diamond-plus disc-3 download
droplet drum ear-off ellipsis ellipsis-vertical eraser expand eye eye-off fast-forward
file-audio file-video film flag flip-horizontal-2 flip-vertical-2 focus fold-horizontal folder folder-open
frame gauge grid-3x3 group hand headphones heart history image image-plus info italic
keyboard languages layers layout-grid link link-2 list loader-circle lock lock-open magnet maximize
megaphone message-square mic mic-off minimize minus moon move move-horizontal
move-vertical music paint-bucket palette pause pencil pipette play plus proportions
rectangle-horizontal rectangle-vertical redo-2 repeat replace rewind rotate-ccw rotate-cw
save scaling scan scissors search settings shapes shrink skip-back skip-forward
sliders-horizontal sliders-vertical smile snowflake sparkles spline split square
square-dashed square-split-horizontal square-stack star step-back step-forward sticker sun
swatch-book thermometer timer trash-2 triangle triangle-alert type undo-2 ungroup unlink
upload vibrate volume-2 volume-x wand-sparkles x zap zoom-in zoom-out
""".split()

NUMBER = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
ARGUMENTS = {"m": 2, "l": 2, "h": 1, "v": 1, "c": 6, "s": 4, "q": 4, "t": 2, "a": 7, "z": 0}


def spaced(path):
    """Writes every number apart: Android misreads arc flags run together ("0 01.5")."""
    out, at, command, count = [], 0, "", 0
    while at < len(path):
        if path[at] in " ,\n\t":
            at += 1
        elif path[at].isalpha():
            command, count = path[at], 0
            out.append(command)
            at += 1
        elif command in "aA" and count % 7 in (3, 4):
            out.append(path[at])
            at, count = at + 1, count + 1
        else:
            number = NUMBER.match(path, at)
            if not number:
                raise ValueError(f"cannot read {path[at:]!r}")
            out.append(number.group())
            at, count = number.end(), count + 1
        wanted = ARGUMENTS[command.lower()]
        if wanted == 0 and count:
            raise ValueError("numbers after a closed path")
    return " ".join(out)


def ellipse(cx, cy, rx, ry):
    return f"M{cx - rx:g},{cy} a{rx:g},{ry:g} 0 1 0 {2 * rx:g},0 a{rx:g},{ry:g} 0 1 0 {-2 * rx:g},0 z"


def rectangle(x, y, w, h, r):
    if not r:
        return f"M{x:g},{y:g} h{w:g} v{h:g} h{-w:g} z"
    corner = f"a{r:g},{r:g} 0 0 1"
    return (
        f"M{x + r:g},{y:g} h{w - 2 * r:g} {corner} {r:g},{r:g} v{h - 2 * r:g} {corner} {-r:g},{r:g} "
        f"h{2 * r - w:g} {corner} {-r:g},{-r:g} v{2 * r - h:g} {corner} {r:g},{-r:g} z"
    )


def outline(shape):
    """The path data of one SVG shape."""
    kind = shape.tag.split("}")[1]

    def n(name, default=0.0):
        return float(shape.get(name, default))

    if kind == "path":
        return spaced(shape.get("d"))
    if kind == "circle":
        return ellipse(n("cx"), n("cy"), n("r"), n("r"))
    if kind == "ellipse":
        return ellipse(n("cx"), n("cy"), n("rx"), n("ry"))
    if kind == "rect":
        return rectangle(n("x"), n("y"), n("width"), n("height"), n("rx", shape.get("ry", 0)))
    if kind == "line":
        return f"M{n('x1'):g},{n('y1'):g} L{n('x2'):g},{n('y2'):g}"
    if kind in ("polyline", "polygon"):
        points = " ".join(NUMBER.findall(shape.get("points")))
        return f"M {points}" + (" z" if kind == "polygon" else "")
    raise ValueError(f"unknown shape {kind}")


def convert(name):
    root = ET.parse(SOURCE / f"{name}.svg").getroot()
    if any(shape.get("transform") for shape in root.iter()):
        raise ValueError(f"{name}: transforms are not supported")
    paths = []
    for shape in root:
        filled = shape.get("fill", root.get("fill")) != "none"
        fill = '\n        android:fillColor="#FFFFFFFF"' if filled else ""
        paths.append(
            f'    <path\n        android:pathData="{outline(shape)}"{fill}\n'
            f'        android:strokeColor="#FFFFFFFF"\n'
            f'        android:strokeWidth="{root.get("stroke-width")}"\n'
            f'        android:strokeLineCap="round"\n        android:strokeLineJoin="round" />'
        )
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<!-- Lucide icon (ISC licence), made by apps/android/tools/icons.py. -->\n"
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        '    android:width="24dp"\n    android:height="24dp"\n'
        '    android:viewportWidth="24"\n    android:viewportHeight="24">\n'
        + "\n".join(paths)
        + "\n</vector>\n"
    )


if __name__ == "__main__":
    for name in NAMES:
        (TARGET / f"ic_{name.replace('-', '_')}.xml").write_text(convert(name))
    print(f"{len(NAMES)} icons written to {TARGET}")
