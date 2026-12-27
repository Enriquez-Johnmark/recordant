"""Reads text out of one file (W4.1, D-201), in a container that can reach
nothing. src/tools.rs says what to run:

    read.py picture            a photo or a page as a JPEG
    read.py pdf FIRST LAST     pages of a PDF, as pictures of them
    read.py sheets FIRST LAST  pages of a PDF, as they look (see `sheets`)
    read.py email              the words of an email
    read.py diagram            the words of a Visio (.vsdx) or draw.io file

The file is /in/file. Each page becomes one file in /tmp/out, named so that
their order is the pages' own: {"text": "...", "sure": 0.98, "places": [...]},
where `sure` is how sure the reader is of a picture, from 0 to 1, and `places`
where the words stand on it: [words, x, y, angle, length, height] for each
piece of a line, in ten-thousandths of the picture's width, from its upper
left corner. x and y are where the words begin, at the foot of the letters;
the angle is which way they run, 0 to the right and 90 down.
"""

import base64
import email
import email.policy
import html
import json
import math
import re
import sys
import urllib.parse
import zipfile
import zlib
from pathlib import Path
from xml.etree import ElementTree

FILE = "/in/file"
OUT = Path("/tmp/out")
# A page as a picture: 200 dots an inch, as a scanner makes it, and never more
# than this many on its long side. A building plan would be far larger.
DOTS = 200
LONGEST = 4000
# No page has more words than this; a file made to fill our database might.
MOST = 200_000


def page(number, text, sure=None, places=None):
    text = text.replace("\x00", "").strip()[:MOST]
    said = {"text": text, "sure": sure}
    if places is not None:
        said["places"] = places
    content = json.dumps(said, ensure_ascii=False)
    (OUT / f"{number:06}").write_text(content, encoding="utf-8", errors="replace")


def reader():
    # Here, because only pictures need it and it takes a second to load.
    import onnxruntime
    from rapidocr import RapidOCR

    # It has no network to send anything over, and is not to try.
    onnxruntime.disable_telemetry_events()
    return RapidOCR(
        params={
            "Global.log_level": "error",
            "Rec.lang_type": "tl",
            # The container has one processor, and does not say so: with a
            # thread for each of the machine's it takes half as long again.
            "EngineConfig.onnxruntime.intra_op_num_threads": 1,
        }
    )


def look(engine, picture):
    """What stands where on the picture: for each piece of a line its corners,
    whether the engine turned it round to read it, its words and how sure it
    is of them."""
    small, record = engine.preprocess_img(engine.load_img(picture))
    where, turned, said, _ = engine.run_ocr_steps(small, record)
    if said.txts is None:
        return []
    pieces = zip(where.boxes, engine.get_rotated_180_flags(turned), said.txts, said.scores)
    return [piece for piece in pieces if piece[2].strip() and piece[3] >= engine.text_score]


def runs(corners, turned):
    """Which way a piece is read, as an angle: 0 from left to right, 90 from
    the top down. The engine lays a tall one on its side, top to the left."""
    along, down = corners[1] - corners[0], corners[3] - corners[0]
    if math.hypot(*down) >= 1.5 * math.hypot(*along):
        along = down
    return math.degrees(math.atan2(along[1], along[0])) + (180 if turned else 0)


def upright(pieces):
    """How far the page must be turned back, and by how little each piece
    may differ: most of its letters say which way is up, and those that agree
    say how askew it lies."""
    ways = [(runs(corners, turned), len(text)) for corners, turned, text, _ in pieces]
    votes = [0, 0, 0, 0]
    for way, letters in ways:
        votes[round(way / 90) % 4] += letters
    most = votes.index(max(votes)) * 90
    askew = sorted(((way - most + 180) % 360 - 180, letters) for way, letters in ways)
    askew = [(way, letters) for way, letters in askew if abs(way) < 45]
    half = sum(letters for _, letters in askew) / 2
    for way, letters in askew:
        half -= letters
        if half <= 0:
            return most + way
    return most


def lines(pieces):
    """The words found, those on one line of the page side by side, and the
    lines from the top down as someone reads them, however the page lay on
    the scanner."""
    angle = math.radians(-upright(pieces))
    cos, sin = math.cos(angle), math.sin(angle)
    placed = []
    for corners, _, text, _ in pieces:
        across = [x * cos - y * sin for x, y in corners]
        down = [x * sin + y * cos for x, y in corners]
        placed.append((sum(down) / 4, max(down) - min(down), min(across), text))
    placed.sort(key=lambda piece: piece[0])
    rows = []
    for piece in placed:
        if rows and piece[0] - rows[-1][-1][0] < min(piece[1], rows[-1][-1][1]) / 2:
            rows[-1].append(piece)
        else:
            rows.append([piece])
    return "\n".join(
        " ".join(piece[3] for piece in sorted(row, key=lambda piece: piece[2])) for row in rows
    )


def places(pieces, width):
    """Where the pieces stand on a picture so wide."""
    unit = 10_000 / width
    said = []
    for corners, turned, text, _ in pieces:
        way = math.radians(runs(corners, turned))
        ahead, foot = (math.cos(way), math.sin(way)), (-math.sin(way), math.cos(way))
        along = [x * ahead[0] + y * ahead[1] for x, y in corners]
        down = [x * foot[0] + y * foot[1] for x, y in corners]
        # The corner that is furthest back and furthest down begins them.
        first = max(range(4), key=lambda corner: down[corner] - along[corner])
        x, y = corners[first]
        length, height = max(along) - min(along), max(down) - min(down)
        said.append(
            [text.replace("\x00", ""), *(round(float(part) * unit) for part in (x, y)), round(math.degrees(way), 1)]
            + [round(float(part) * unit) for part in (length, height)]
        )
    return said


def read(engine, number, picture):
    import cv2

    pieces = look(engine, picture)
    if not pieces:
        # Speckles, as on a fax or a scan in black and white, can hide every
        # word of a page that people read with ease. Smoothed, it shows them.
        pieces = look(engine, cv2.GaussianBlur(picture, (3, 3), 0))
    if not pieces:
        return page(number, "", 0.0)
    letters = sum(len(text) for *_, text, _ in pieces)
    sure = sum(score * len(text) for *_, text, score in pieces) / letters
    page(number, lines(pieces), round(float(sure), 3), places(pieces, picture.shape[1]))


def picture():
    import cv2

    read(reader(), 1, cv2.imread(FILE))


def pdf(first, last):
    import pypdfium2

    engine = reader()
    document = pypdfium2.PdfDocument(FILE)
    for number in range(first, last + 1):
        sheet = document[number - 1]
        scale = min(DOTS / 72, LONGEST / max(*sheet.get_size(), 1))
        read(engine, number, sheet.render(scale=scale).to_numpy())


def sheets(first, last):
    """Pages as they look, each two files: a JPEG, and the words the page has
    of its own with where they stand, for a copy whose pages are pictures
    (W9.5, D-213): {"wide": points, "places": [...]}."""
    import pypdfium2

    document = pypdfium2.PdfDocument(FILE)
    for number in range(first, last + 1):
        sheet = document[number - 1]
        width, height = sheet.get_size()
        scale = min(DOTS / 72, LONGEST / max(width, height, 1))
        picture = sheet.render(scale=scale).to_pil().convert("RGB")
        # One without colour is kept so, and takes less room.
        if grey(picture):
            picture = picture.convert("L")
        picture.save(OUT / f"{number:06}-1", "JPEG", quality=80, optimize=True)
        said = {"wide": width, "places": own_places(sheet, width, height)}
        (OUT / f"{number:06}-2").write_text(json.dumps(said, ensure_ascii=False), encoding="utf-8", errors="replace")


def grey(picture):
    from PIL import ImageChops

    red, green, blue = picture.split()
    apart = (ImageChops.difference(*two).getextrema()[1] for two in ((red, green), (green, blue)))
    # A grey page that was a JPEG before has a trace of colour here and there.
    return max(apart) <= 8


def own_places(sheet, width, height):
    """The words a page has of its own, a line or a part of one at a time."""
    words, unit = sheet.get_textpage(), 10_000 / max(width, 1)
    said, left = [], MOST
    turned = sheet.get_rotation()
    left_edge, foot, _, _ = sheet.get_cropbox()
    for index in range(words.count_rects()):
        low_x, low_y, high_x, high_y = words.get_rect(index)
        text = " ".join(words.get_text_bounded(low_x, low_y, high_x, high_y).replace("\x00", "").split())
        left -= len(text)
        if not text or left < 0:
            continue
        # From the PDF's own corner, below, to the one people see.
        low_x, high_x, low_y, high_y = low_x - left_edge, high_x - left_edge, low_y - foot, high_y - foot
        long, tall = high_x - low_x, high_y - low_y
        x, y = {
            0: (low_x, height - low_y),
            90: (low_y, low_x),
            180: (width - low_x, low_y),
            270: (width - low_y, height - low_x),
        }[turned]
        said.append([text, *(round(part * unit) for part in (x, y)), turned, round(long * unit), round(tall * unit)])
    return said


def plain(markup):
    """The words of a web page or of a label in one."""
    markup = re.sub(r"(?is)<(script|style)\b.*?</\1\s*>", " ", markup)
    markup = re.sub(r"(?i)<(br|/p|/div|/tr|/li|/h[1-6])\b[^>]*>", "\n", markup)
    return html.unescape(re.sub(r"<[^>]*>", " ", markup))


def mail():
    with open(FILE, "rb") as file:
        message = email.message_from_binary_file(file, policy=email.policy.default)
    said = [f"{name}: {message[name]}" for name in ("Subject", "From", "To", "Cc", "Date") if message[name]]
    body = message.get_body(("plain", "html"))
    if body is not None:
        text = body.get_content()
        said.append(plain(text) if body.get_content_type() == "text/html" else text)
    said += [f"Attached: {part.get_filename()}" for part in message.iter_attachments() if part.get_filename()]
    page(1, "\n".join(said))


def diagram():
    if zipfile.is_zipfile(FILE):
        visio()
    else:
        drawio()


def visio():
    with zipfile.ZipFile(FILE) as archive:
        names = [name for name in archive.namelist() if re.fullmatch(r"visio/pages/page\d+\.xml", name)]
        names.sort(key=lambda name: int(re.sub(r"\D", "", name)))
        for number, name in enumerate(names, 1):
            root = ElementTree.fromstring(archive.read(name))
            texts = [" ".join("".join(node.itertext()).split()) for node in root.iter() if node.tag.rsplit("}")[-1] == "Text"]
            page(number, "\n".join(text for text in texts if text))


def drawio():
    root = ElementTree.parse(FILE).getroot()
    sheets = [root] if root.tag == "mxGraphModel" else list(root.iter("diagram"))
    for number, sheet in enumerate(sheets, 1):
        # A page is kept as it is, or squeezed.
        if len(sheet) == 0 and sheet.text and sheet.text.strip():
            squeezed = base64.b64decode(sheet.text.strip())
            whole = zlib.decompressobj(-15).decompress(squeezed, 50_000_000)
            sheet = ElementTree.fromstring(urllib.parse.unquote(whole.decode()))
        labels = [node.get("value") or node.get("label") for node in sheet.iter()]
        page(number, "\n".join(" ".join(plain(label).split()) for label in labels if label))


if __name__ == "__main__":
    what, *pages = sys.argv[1:]
    {"picture": picture, "pdf": pdf, "sheets": sheets, "email": mail, "diagram": diagram}[what](*map(int, pages))
