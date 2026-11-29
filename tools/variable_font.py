"""Build an experimental Monoxide VF with FontTools.

Use --taylor to estimate a quadratic for each outline point from 19 Rust source
evaluations. Both methods bake 27 masters for standard OpenType interpolation.
"""

import argparse
import json
import subprocess
import tempfile
from pathlib import Path

from fontTools import varLib
from fontTools.designspaceLib import DesignSpaceDocument
from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib.tables._g_l_y_f import Glyph, GlyphCoordinates
from fontTools.ttLib.tables.ttProgram import Program

ROOT = Path(__file__).resolve().parents[1]
AXES = {"wght": "Weight", "wdth": "Width", "XHGT": "x-height"}


def glyph(contours):
    result = Glyph()
    result.numberOfContours = len(contours)
    result.coordinates = GlyphCoordinates()
    result.flags = bytearray()
    result.endPtsOfContours = []
    for contour in contours:
        for x, y, on_curve in contour:
            result.coordinates.append((x, y))
            result.flags.append(on_curve)
        result.endPtsOfContours.append(len(result.coordinates) - 1)
    if result.flags:
        result.flags[0] |= (
            0x40  # OVERLAP_SIMPLE: unions may retain overlapping contours.
        )
    result.program = Program()
    result.program.fromBytecode([])
    return result


def make_master(design, index, names, family):
    info = design["masters"][index]
    builder = FontBuilder(design["upem"], isTTF=True)
    builder.setupGlyphOrder(names)
    builder.setupCharacterMap({ord(c): names[i] for c, i in design["cmap"].items()})
    glyphs = {
        name: glyph(masters[index])
        for name, masters in zip(names, design["glyphs"], strict=True)
    }
    builder.setupGlyf(glyphs)
    builder.setupHorizontalMetrics(
        {name: (info["advance"], getattr(g, "xMin", 0)) for name, g in glyphs.items()}
    )
    cap = info["cap_height"]
    descent = info["descender"]
    builder.setupHorizontalHeader(ascent=cap, descent=descent)
    builder.setupNameTable(
        {
            "familyName": family,
            "styleName": "Regular",
            "fullName": family + " Regular",
            "psName": family.replace(" ", "") + "-Regular",
            "version": "Version 0.001",
            "uniqueFontIdentifier": family + " 0.001",
        }
    )
    builder.setupOS2(
        sTypoAscender=cap,
        sTypoDescender=descent,
        sCapHeight=cap,
        sxHeight=info["x_height"],
        usWeightClass=int(info["location"]["wght"]),
        usWinAscent=max(cap, *(getattr(g, "yMax", 0) for g in glyphs.values())),
        usWinDescent=-min(descent, *(getattr(g, "yMin", 0) for g in glyphs.values())),
    )
    builder.setupPost(isFixedPitch=1)
    return builder.font


def build(design, family):
    doc = DesignSpaceDocument()
    masters = design["masters"]
    for tag, name in AXES.items():
        values = [m["location"][tag] for m in masters]
        doc.addAxisDescriptor(
            tag=tag,
            name=name,
            minimum=min(values),
            default=values[0],
            maximum=max(values),
        )

    names = [f"glyph{i}" for i in range(len(design["glyphs"]))]
    names[0] = ".notdef"
    for index, master in enumerate(masters):
        source = doc.addSourceDescriptor(
            name=f"master{index}",
            location={AXES[k]: v for k, v in master["location"].items()},
        )
        source.font = make_master(design, index, names, family)
    # Keep clipping metrics tall enough for the whole designspace.
    for field in ("usWinAscent", "usWinDescent"):
        limit = max(getattr(s.font["OS/2"], field) for s in doc.sources)
        for source in doc.sources:
            setattr(source.font["OS/2"], field, limit)
    font, _, _ = varLib.build(doc)
    return font


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--taylor",
        action="store_true",
        help="estimate outlines with a second-order Taylor expansion around Regular",
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "design.json"
        subprocess.run(
            [
                "cargo",
                "run",
                "--locked",
                "-p",
                "monoxide-font",
                "--example",
                "variable",
                "--",
                str(path),
                *(["--taylor"] if args.taylor else []),
            ],
            cwd=ROOT,
            check=True,
        )
        design = json.loads(path.read_bytes())
    family = "Monoxide Taylor Experiment" if args.taylor else "Monoxide VF Experiment"
    font = build(design, family)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    font.save(args.output)
    print(
        f"{args.output}: {len(font.getGlyphOrder())} glyphs, {len(design['masters'])} masters"
    )


if __name__ == "__main__":
    main()
