"""Compare the VF to fresh static source renders. Requires FontTools, Pillow and rsvg-convert.

Usage: python3 compare.py FONT.ttf target/debug/examples/variable
"""

import io
import itertools
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from PIL import Image, ImageChops, ImageStat


def cells(count):
    for i in range(count):
        x, y = (i % 12) * 184, (i // 12) * 256
        yield (x, y, x + 184, y + 256)


def render(font, chars):
    names = [".notdef", *(font.getBestCmap()[c] for c in chars)]
    # Use the same rasterizer, origin, and 256 ppem scale for both sets of
    # outlines. Direct glyf access avoids hinting or side-bearing corrections.
    width = 12 * 184
    height = ((len(names) + 11) // 12) * 256
    paths = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">'
    ]
    for name, (x, y, _, _) in zip(names, cells(len(names)), strict=True):
        pen = SVGPathPen(None, ntos=lambda coord: f"{coord:.3f}")
        font["glyf"][name].draw(pen, font["glyf"])
        paths.append(
            f'<path transform="translate({x + 20} {y + 191}) scale(.125 -.125)" d="{pen.getCommands()}"/>'
        )
    png = subprocess.run(
        ["rsvg-convert"],
        input=("".join(paths) + "</svg>").encode(),
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    return Image.open(io.BytesIO(png)).getchannel("A")


def compare(vf, sampler, locations, reference):
    errors = []
    for wght, wdth, xhgt in locations:
        location = {"wght": wght, "wdth": wdth, "XHGT": xhgt}
        subprocess.run([sampler, reference, *map(str, location.values())], check=True)
        source = TTFont(reference)
        inst = instantiateVariableFont(vf, location)
        chars = sorted(source.getBestCmap())
        assert chars == sorted(inst.getBestCmap())
        assert len(source.getGlyphOrder()) == len(inst.getGlyphOrder())
        widths = {advance for advance, _ in inst["hmtx"].metrics.values()}
        assert len(widths) == 1 and abs(widths.pop() - wdth * 10.24) <= 1.1
        assert abs(inst["OS/2"].sxHeight - xhgt * 2.048) <= 1.1
        chars = [
            c for c in chars if source["glyf"][source.getBestCmap()[c]].numberOfContours
        ]
        empty = [c for c in source.getBestCmap() if c not in chars]
        assert all(
            inst["glyf"][inst.getBestCmap()[c]].numberOfContours == 0 for c in empty
        )
        labels = [".notdef", *map(chr, chars)]

        target = render(source, chars)
        diff = ImageChops.difference(target, render(inst, chars))
        for label, cell in zip(labels, cells(len(labels)), strict=True):
            ink = ImageStat.Stat(target.crop(cell)).sum[0]
            errors.append(
                (ImageStat.Stat(diff.crop(cell)).sum[0] / ink, label, location)
            )
    worst, label, location = max(errors, key=lambda item: item[0])
    print(
        f"{len(errors)} glyph comparisons, median {statistics.median(e for e, _, _ in errors):.2%}, "
        f"worst {worst:.2%} for {label} at {location}"
    )


if __name__ == "__main__":
    font = TTFont(sys.argv[1])
    sampler = Path(sys.argv[2]).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        reference = Path(tmp) / "reference.ttf"
        compare(
            font,
            sampler,
            itertools.product((300, 400, 500), (90, 100, 110), (475, 525, 575)),
            reference,
        )
        interior = itertools.product((350, 450), (95, 105), (500, 550))
        compare(font, sampler, itertools.chain(interior, [(473, 93, 563)]), reference)
