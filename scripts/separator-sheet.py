#!/usr/bin/env python3
"""Makes the separator sheet people print (W14.4, D-249), src/splitting/separator-sheet.pdf:
the code that `papers` in containers/reader/read.py looks for, twice, so that a
fold or a stain on one leaves the other. Only needed again to change the sheet.

The code is drawn with zxing-cpp, which is in the image of the reader:

    docker run --rm --entrypoint /reader/python/bin/python \\
        --volume "$PWD/scripts:/scripts:ro" recordant-reader \\
        /scripts/separator-sheet.py > src/splitting/separator-sheet.pdf
"""

import sys

import numpy
import zxingcpp

SAYS = "RECORDANT NEXT DOCUMENT"
WIDE, HIGH = 595, 842  # A4, which also fits Letter and Legal with its margins
SIDE = 230  # points: read at any setting of a scanner


def middle(text, size, y, bold=False):
    # Wide enough for Helvetica: half its size for a letter, more or less.
    from PIL import ImageFont

    long = ImageFont.load_default(size).getlength(text) * (1.12 if bold else 1)
    font = "F2" if bold else "F1"
    return f"BT /{font} {size} Tf {WIDE / 2 - long / 2:.1f} {y} Td ({text}) Tj ET\n"


def code(y):
    drawn = zxingcpp.create_barcode(SAYS, zxingcpp.BarcodeFormat.QRCode, ec_level="H")
    dots = numpy.array(drawn.to_image(scale=1)) < 128
    rows, columns = numpy.where(dots.any(1))[0], numpy.where(dots.any(0))[0]
    dots = dots[rows[0] : rows[-1] + 1, columns[0] : columns[-1] + 1]
    dot, left = SIDE / len(dots), (WIDE - SIDE) / 2
    squares = (
        f"{left + x * dot:.2f} {y + SIDE - (row + 1) * dot:.2f} {dot:.2f} {dot:.2f} re\n"
        for row, line in enumerate(dots)
        for x, dark in enumerate(line)
        if dark
    )
    return "".join(squares) + "f\n"


drawing = (
    code(HIGH - 60 - SIDE)
    + middle("NEXT DOCUMENT", 34, 472, bold=True)
    + middle("Separator sheet for Recordant", 15, 440)
    + middle("Put one between two papers and scan them all together.", 12, 408)
    + middle("The scan is split here, and this page is left out. Use it again.", 12, 390)
    + code(90)
)
parts = [
    b"<< /Type /Catalog /Pages 2 0 R >>",
    b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDE} {HIGH}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>".encode(),
    f"<< /Length {len(drawing)} >>\nstream\n{drawing}endstream".encode(),
    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>",
    b"<< /Title (Separator sheet) >>",
]
file, places = b"%PDF-1.4\n", []
for number, part in enumerate(parts, 1):
    places.append(len(file))
    file += b"%d 0 obj\n%b\nendobj\n" % (number, part)
start = len(file)
file += b"xref\n0 %d\n0000000000 65535 f \n" % (len(parts) + 1)
file += b"".join(b"%010d 00000 n \n" % place for place in places)
file += b"trailer\n<< /Size %d /Root 1 0 R /Info 7 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(parts) + 1, start)
sys.stdout.buffer.write(file)
