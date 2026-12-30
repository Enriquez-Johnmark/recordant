"""Reads text out of one file (W4.1, D-201), in a container that can reach
nothing. src/tools.rs says what to run:

    read.py picture            a photo or a page as a JPEG
    read.py pdf FIRST LAST     pages of a PDF, as pictures of them
    read.py sheets FIRST LAST  pages of a PDF, as they look (see `sheets`)
    read.py codes              the codes on a photo (see `codes`)
    read.py codes FIRST LAST   those on pages of a PDF
    read.py papers FIRST LAST  where a new paper begins in a scan (see `papers`)
    read.py unlock             an Office file without its password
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
    from rapidocr.utils.process_img import map_boxes_to_original

    small, record = engine.preprocess_img(engine.load_img(picture))
    where, turned, said, _ = engine.run_ocr_steps(small, record)
    if said.txts is None:
        return []
    # It makes a page this large smaller before it looks, so what it says is
    # put back to where it stands on the picture itself.
    where.boxes = map_boxes_to_original(where.boxes, record, *picture.shape[:2])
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


# A page with more pieces than this is full, and the engine sees all of it.
FEW = 20
# How much of the page is looked at around what was missed, at least.
AROUND = 900


def missed(picture, pieces):
    """The parts of the page where something is written that no piece covers,
    as (left, top, right, bottom)."""
    import cv2
    import numpy

    grey = picture if picture.ndim == 2 else picture[:, :, :3].min(axis=2)
    high, wide = grey.shape
    ink = cv2.medianBlur(numpy.ascontiguousarray(grey), 3) < float(numpy.median(grey)) - 70
    ink = ink.astype(numpy.uint8)
    for corners, *_ in pieces:
        cv2.fillPoly(ink, [numpy.int32(corners)], 0)
    # Letters alone: not a speckle, a rule, a frame or a photo.
    _, marks, sizes, _ = cv2.connectedComponentsWithStats(ink, connectivity=8)
    long = sizes[:, [cv2.CC_STAT_WIDTH, cv2.CC_STAT_HEIGHT]].max(axis=1)
    letters = (long >= 9) & (long <= 200)
    letters[0] = False
    near = cv2.dilate(letters[marks].astype(numpy.uint8), numpy.ones((41, 121), numpy.uint8))
    _, _, blocks, _ = cv2.connectedComponentsWithStats(near, connectivity=8)
    parts = []
    # The largest first, and not every spot of a dirty page.
    for left, top, long, tall, _ in sorted(blocks[1:].tolist(), key=lambda block: -block[4])[:6]:
        right, bottom = left + long, top + tall
        if any(x <= left and y <= top and right <= to and bottom <= down for x, y, to, down in parts):
            continue
        x = max(0, min(left - (AROUND - long) // 2, left - 40, wide - AROUND))
        y = max(0, min(top - (AROUND - tall) // 2, top - 40, high - AROUND))
        parts.append((x, y, min(wide, max(x + AROUND, right + 40)), min(high, max(y + AROUND, bottom + 40))))
    return parts


def look_again(engine, picture, pieces):
    """The pieces with what the engine missed at first. A line or two on a page
    that is white otherwise are too little for it, and close up it sees them
    well: a cover sheet, "Annex A", a page with only a name."""
    import numpy

    for left, top, right, bottom in missed(picture, pieces):
        for corners, *rest in look(engine, picture[top:bottom, left:right]):
            new = (numpy.float32(corners + [left, top]), *rest)
            # Of a line of which it saw a part before, the longer one stays.
            same = [old for old in pieces if within(old, new) or within(new, old)]
            if len(new[2]) > sum(len(old[2]) for old in same):
                pieces = [old for old in pieces if not any(old is one for one in same)] + [new]
    return pieces


def within(piece, other):
    """Whether the middle of one piece is on the other."""
    import cv2
    import numpy

    middle = tuple(map(float, piece[0].mean(axis=0)))
    return cv2.pointPolygonTest(numpy.float32(other[0]), middle, False) >= 0


def read(engine, number, picture):
    import cv2

    pieces = look(engine, picture)
    if len(pieces) < FEW:
        pieces = look_again(engine, picture, pieces)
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
    """The words a page has of its own, a line or a part of one at a time.
    They are put together from the letters, each where it stands: what pdfium
    calls a part of a line is a letter or two where they are set close."""
    import math

    import pypdfium2.raw as raw
    from ctypes import byref

    words, unit = sheet.get_textpage(), 10_000 / max(width, 1)
    turned = sheet.get_rotation()
    left_edge, foot_edge, _, _ = sheet.get_cropbox()
    said, now, left = [], None, MOST

    def seen(x, y):
        """From the PDF's own corner, below, to the one people see."""
        x, y = x - left_edge, y - foot_edge
        return {0: (x, height - y), 90: (y, x), 180: (width - x, y), 270: (width - y, height - x)}[turned]

    def end():
        text = "".join(now["text"]).encode("utf-16", "surrogatepass").decode("utf-16", "replace")
        text = " ".join(text.split())
        if text:
            cos, sin = math.cos(math.radians(now["way"])), math.sin(math.radians(now["way"]))
            x = now["from"] * cos - now["foot"] * sin
            y = now["from"] * sin + now["foot"] * cos
            long, tall = now["to"] - now["from"], now["foot"] - now["top"]
            said.append([text, *(round(part * unit) for part in (x, y)), now["way"], round(long * unit), round(tall * unit)])

    for index in range(min(words.count_chars(), MOST)):
        code = raw.FPDFText_GetUnicode(words, index)
        # A hyphen at the end of a line is a 2 to pdfium.
        letter = "-" if code == 2 else chr(code)
        if code == 0 or letter in "\r\n":
            continue
        if letter.isspace():
            if now:
                now["text"].append(" ")
            continue
        box = raw.FS_RECTF()
        if not raw.FPDFText_GetLooseCharBox(words, index, byref(box)):
            continue
        way = round(turned - math.degrees(raw.FPDFText_GetCharAngle(words, index)), 1) % 360
        cos, sin = math.cos(math.radians(way)), math.sin(math.radians(way))
        corners = [seen(x, y) for x in (box.left, box.right) for y in (box.bottom, box.top)]
        along = [x * cos + y * sin for x, y in corners]
        across = [y * cos - x * sin for x, y in corners]
        start, stop, top, foot = min(along), max(along), min(across), max(across)
        tall = max(foot - top, 0.01)
        # The same line, and no further away than two spaces.
        goes_on = now and now["way"] == way and abs(now["foot"] - foot) < tall / 2 and -tall / 2 < start - now["to"] < tall / 2
        if not goes_on:
            if now:
                end()
            now = {"text": [], "way": way, "from": start, "to": stop, "top": top, "foot": foot}
        now["text"].append(letter)
        now["to"], now["top"], now["foot"] = max(now["to"], stop), min(now["top"], top), max(now["foot"], foot)
    if now:
        end()
    return said


def codes(first=None, last=None):
    """The QR codes and barcodes of each page, one file for each (W14.5,
    D-218): {"codes": [["square", "OR-2026-0042"]], "places": [...]}, a
    "square" or a "bars" code with what it holds. `places` are the words the
    page has of its own, where a table is looked for. The barcodes of goods
    are not asked for: they say nothing of the Document."""
    if first is None:
        import cv2

        return found(1, cv2.imread(FILE, cv2.IMREAD_GRAYSCALE), [])
    import pypdfium2

    document = pypdfium2.PdfDocument(FILE)
    for number in range(first, last + 1):
        sheet = document[number - 1]
        width, height = sheet.get_size()
        scale = min(DOTS / 72, LONGEST / max(width, height, 1))
        picture = sheet.render(scale=scale, grayscale=True).to_numpy()
        found(number, picture, own_places(sheet, width, height))


def found(number, picture, places):
    import zxingcpp

    kind = zxingcpp.BarcodeFormat
    square = {kind.QRCode, kind.MicroQRCode, kind.RMQRCode, kind.DataMatrix, kind.PDF417, kind.Aztec}
    bars = {kind.Code128, kind.Code39, kind.Code93}
    said = []
    for one in zxingcpp.read_barcodes(picture, formats=[*square, *bars])[:20]:
        said.append(["square" if one.symbology in square else "bars", one.text.replace("\x00", "")[:4000]])
    content = json.dumps({"codes": said, "places": places}, ensure_ascii=False)
    (OUT / f"{number:06}").write_text(content, encoding="utf-8", errors="replace")


# What the code on our separator sheet says (src/splitting.rs,
# src/splitting/separator-sheet.pdf).
SEPARATOR = "RECORDANT NEXT DOCUMENT"


def papers(first, last):
    """What each page says of where a new paper begins (W14.4, D-249): one
    word, "sheet" for our separator sheet, "blank" for the empty side of a
    paper, or "page"."""
    import pypdfium2
    import zxingcpp

    document = pypdfium2.PdfDocument(FILE)
    for number in range(first, last + 1):
        sheet = document[number - 1]
        scale = min(DOTS / 72, LONGEST / max(*sheet.get_size(), 1))
        picture = sheet.render(scale=scale, grayscale=True).to_numpy().squeeze()
        said = "page"
        if any(code.text == SEPARATOR for code in zxingcpp.read_barcodes(picture, formats=[zxingcpp.BarcodeFormat.QRCode])):
            said = "sheet"
        elif scanned(sheet) and empty(picture):
            said = "blank"
        (OUT / f"{number:06}").write_text(said)


def scanned(sheet):
    """Whether the page is a picture, as from a scanner. An empty page that
    someone typed parts nothing."""
    import pypdfium2.raw as raw

    width, height = sheet.get_size()
    for picture in sheet.get_objects(filter=[raw.FPDF_PAGEOBJ_IMAGE]):
        left, foot, right, top = picture.get_bounds()
        if (right - left) * (top - foot) >= 0.8 * width * height:
            return True
    return False


def empty(picture):
    """Whether nobody wrote on the page. Its edges are not looked at, where
    holes and the shadow of the paper are, nor are speckles, a streak of the
    scanner or what shows through from the other side."""
    import cv2
    import numpy

    high, wide = picture.shape
    # Clear of the holes, which are up to 15 mm from the edge.
    middle = picture[high * 6 // 100 : high * 94 // 100, wide * 8 // 100 : wide * 92 // 100]
    middle = cv2.medianBlur(numpy.ascontiguousarray(middle), 3)
    ink = (middle < float(numpy.median(middle)) - 70).astype(numpy.uint8)
    _, _, marks, _ = cv2.connectedComponentsWithStats(ink, connectivity=8)
    sizes = marks[1:, [cv2.CC_STAT_WIDTH, cv2.CC_STAT_HEIGHT, cv2.CC_STAT_AREA]]
    letters = 0
    for long, tall, area in sizes:
        if min(long, tall) < 4 or max(long, tall) < 9:
            continue
        # A stamp, a line someone drew by hand or a word run together.
        if max(long, tall) >= 60 and min(long, tall) >= 10:
            return False
        letters += 1
    return letters < 3


def plain(markup):
    """The words of a web page or of a label in one."""
    markup = re.sub(r"(?is)<(script|style)\b.*?</\1\s*>", " ", markup)
    markup = re.sub(r"(?i)<(br|/p|/div|/tr|/li|/h[1-6])\b[^>]*>", "\n", markup)
    return html.unescape(re.sub(r"<[^>]*>", " ", markup))


def mail():
    with open(FILE, "rb") as file:
        message = email.message_from_binary_file(file, policy=email.policy.default)
    # One line each, so that no subject can pass for another line.
    said = [f"{name}: {' '.join(str(message[name]).split())}" for name in ("Subject", "From", "To", "Cc", "Date") if message[name]]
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


def unlock():
    """Takes the password off a Word, Excel or PowerPoint file (W14.7). It
    comes through the pipe, whole: it may have spaces at its ends."""
    import msoffcrypto
    from msoffcrypto.exceptions import InvalidKeyError

    password = sys.stdin.read()
    with open(FILE, "rb") as file, open(OUT / "1", "wb") as out:
        locked = msoffcrypto.OfficeFile(file)
        try:
            locked.load_key(password=password, verify_password=True)
        except InvalidKeyError:
            sys.exit("Incorrect password")
        locked.decrypt(out)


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
    {"picture": picture, "pdf": pdf, "sheets": sheets, "codes": codes, "papers": papers, "unlock": unlock, "email": mail, "diagram": diagram}[what](*map(int, pages))
