#!/usr/bin/env python3
"""Make the Android app's check pictures, each with the answer it should give.

    python3 scripts/android_test_photos.py        # writes photos/test-set/ and its expected.json

Text set in known words (receipt, tilted sign, serif page, dark mode, contact details, a
screenshot, words over a photo), photos placed in known cities (GPS) on known dates, a photo
stored sideways with an EXIF turn, the same picture as WebP, HEIC, GIF and PNG with
transparency, a group of four faces, an 8000-pixel photo, a panorama, a tiny picture and a
broken file, three more text pictures and a short video (ffmpeg). The demo photos
(site/demo/photos) are the raw material; the fonts are macOS's. Needs Pillow, plus exiftool and
sips (macOS) for the EXIF fields and HEIC.
"""
import json, pathlib, shutil, subprocess, sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).resolve().parents[1]
DEMO = ROOT / "site" / "demo" / "photos"
OUT = ROOT / "photos" / "test-set"
FONTS = pathlib.Path("/System/Library/Fonts/Supplemental")


def font(name, size):
    try:
        return ImageFont.truetype(str(FONTS / name), size)
    except OSError:
        return ImageFont.load_default(size)


def lines_on(img, lines, fnt, at, fill, gap=1.45):
    d = ImageDraw.Draw(img)
    x, y = at
    for ln in lines:
        d.text((x, y), ln, font=fnt, fill=fill)
        y += int(fnt.size * gap)
    return img


def exif(path, *args):
    subprocess.run(["exiftool", "-q", "-overwrite_original", *args, str(path)], check=True)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*"):
        old.unlink()
    expected = {}

    def add(name, folder="DCIM/Camera", **want):
        expected[name] = {"folder": folder, **want}

    # ---------------------------------------------------------------- text
    receipt = ["GREEN LEAF BISTRO", "MG Road, Bengaluru", "", "Masala Dosa      120.00",
               "Filter Coffee     60.00", "Total            180.00", "", "Thank you!"]
    im = Image.new("RGB", (900, 1100), (250, 249, 245))
    lines_on(im, receipt, font("Arial.ttf", 40), (70, 80), (30, 30, 30))
    im = im.filter(ImageFilter.GaussianBlur(0.6))
    im.save(OUT / "text_receipt.jpg", quality=88)
    add("text_receipt.jpg", text=[l for l in receipt if l], tags=["receipt", "document"])

    sign = Image.new("RGB", (1000, 360), (200, 30, 35))
    lines_on(sign, ["EXIT ONLY"], font("Arial Bold.ttf", 150), (60, 90), (255, 255, 255))
    bg = Image.new("RGB", (1400, 900), (120, 124, 128))
    sign = sign.rotate(7, expand=True, fillcolor=(120, 124, 128))
    bg.paste(sign, (160, 220))
    bg.save(OUT / "text_sign_tilted.jpg", quality=90)
    add("text_sign_tilted.jpg", text=["EXIT ONLY"], tags=["sign"])

    page = ["Meeting notes for the quarterly review.", "The budget for the garden project",
            "was approved on Friday afternoon.", "Next meeting: Tuesday at nine."]
    im = Image.new("RGB", (1200, 700), (255, 255, 255))
    lines_on(im, page, font("Georgia.ttf", 44), (80, 120), (20, 20, 20))
    im.save(OUT / "text_document_serif.jpg", quality=90)
    add("text_document_serif.jpg", text=page, tags=["text"])

    dark = ["Flight AI 504", "Departs 09:45", "Gate 22"]
    im = Image.new("RGB", (1080, 900), (18, 18, 20))
    lines_on(im, dark, font("Verdana.ttf", 72), (90, 160), (240, 240, 240))
    im.save(OUT / "text_dark_mode.png")
    add("text_dark_mode.png", text=dark)

    contact = ["Call +91 80 4567 1234", "hello@example.com", "www.example.org"]
    im = Image.new("RGB", (1100, 600), (236, 242, 250))
    lines_on(im, contact, font("Arial.ttf", 56), (80, 120), (20, 40, 90))
    im.save(OUT / "text_contact.jpg", quality=90)
    add("text_contact.jpg", text=contact)

    shot = ["Settings", "Wi-Fi", "Bluetooth", "Battery 82%", "Storage 64 GB used", "Display"]
    im = Image.new("RGB", (1080, 2160), (248, 248, 250))
    d = ImageDraw.Draw(im)
    lines_on(im, shot[:1], font("Arial Bold.ttf", 84), (60, 160), (10, 10, 10))
    for i, ln in enumerate(shot[1:]):
        y = 420 + i * 200
        d.line((60, y - 40, 1020, y - 40), fill=(220, 220, 225), width=2)
        d.text((60, y), ln, font=font("Arial.ttf", 56), fill=(25, 25, 25))
    im.save(OUT / "Screenshot_settings.png")
    add("Screenshot_settings.png", folder="Pictures/Screenshots", text=shot, tags=["screenshot"])

    photo = Image.open(DEMO / "1052.jpg").convert("RGB")
    d = ImageDraw.Draw(photo)
    f = font("Arial Bold.ttf", int(photo.width / 9))
    for dx, dy, c in [(4, 4, (0, 0, 0)), (0, 0, (255, 255, 255))]:
        d.text((photo.width * 0.08 + dx, photo.height * 0.35 + dy), "SUMMER SALE", font=f, fill=c)
        d.text((photo.width * 0.08 + dx, photo.height * 0.35 + f.size * 1.3 + dy), "50% OFF", font=f, fill=c)
    photo.save(OUT / "text_on_photo.jpg", quality=90)
    add("text_on_photo.jpg", text=["SUMMER SALE", "50% OFF"])

    # ---------------------------------------------------------------- places and dates
    places = [
        ("place_paris.jpg", "43", 48.8584, 2.2945, "France", "Paris", "2019:07:14 10:30:00"),
        ("place_tokyo.jpg", "274", 35.6595, 139.7005, "Japan", "Tokyo", "2021:12:31 23:30:00"),
        ("place_newyork.jpg", "1029", 40.7580, -73.9855, "United States", "New York", "2018:03:02 08:15:00"),
        ("place_bengaluru.jpg", "766", 12.9716, 77.5946, "India", "Bengaluru", "2023:01:26 16:00:00"),
        ("place_sydney.jpg", "845", -33.8568, 151.2153, "Australia", "Sydney", "2020:11:08 06:10:00"),
    ]
    for name, src, lat, lon, country, city, when in places:
        shutil.copy(DEMO / f"{src}.jpg", OUT / name)
        exif(OUT / name, f"-GPSLatitude={abs(lat)}", f"-GPSLatitudeRef={'N' if lat >= 0 else 'S'}",
             f"-GPSLongitude={abs(lon)}", f"-GPSLongitudeRef={'E' if lon >= 0 else 'W'}",
             f"-DateTimeOriginal={when}", f"-CreateDate={when}")
        add(name, country=country, city=city, year=when[:4], same_as=f"{src}.jpg")

    # ---------------------------------------------------------------- orientation and formats
    up = Image.open(DEMO / "237.jpg")
    up.rotate(90, expand=True).save(OUT / "rotated_exif_dog.jpg", quality=92)   # stored on its side
    exif(OUT / "rotated_exif_dog.jpg", "-Orientation=6", "-n")                    # "turn 90° to show"
    add("rotated_exif_dog.jpg", tags=["dog"], same_as="237.jpg")

    Image.open(DEMO / "837.jpg").save(OUT / "format_dog.webp", quality=90)
    add("format_dog.webp", tags=["dog"], same_as="837.jpg")
    subprocess.run(["sips", "-s", "format", "heic", str(DEMO / "1040.jpg"), "--out", str(OUT / "format_castle.heic")],
                   check=True, capture_output=True)
    add("format_castle.heic", tags=["castle"], same_as="1040.jpg")
    Image.open(DEMO / "200.jpg").convert("P", palette=Image.ADAPTIVE).save(OUT / "format_cow.gif")
    add("format_cow.gif", tags=["cow"], same_as="200.jpg")
    logo = Image.new("RGBA", (800, 800), (0, 0, 0, 0))
    d = ImageDraw.Draw(logo)
    d.ellipse((100, 100, 700, 700), fill=(240, 120, 30, 255))
    d.text((235, 330), "ACME", font=font("Arial Bold.ttf", 130), fill=(255, 255, 255, 255))
    logo.save(OUT / "format_logo_transparent.png")
    add("format_logo_transparent.png", text=["ACME"])

    # ---------------------------------------------------------------- faces
    tiles = [Image.open(DEMO / f"{i}.jpg").convert("RGB") for i in ["1027", "823", "832", "64"]]
    side = 700
    group = Image.new("RGB", (side * 2, side * 2))
    for k, t in enumerate(tiles):
        s = side / min(t.size)
        t = t.resize((max(side, round(t.width * s)), max(side, round(t.height * s))))
        x0, y0 = (t.width - side) // 2, (t.height - side) // 2
        group.paste(t.crop((x0, y0, x0 + side, y0 + side)), ((k % 2) * side, (k // 2) * side))
    group.save(OUT / "faces_group_of_four.jpg", quality=90)
    # At least four: YuNet also takes the hand holding the camera in 823.jpg for a face (the
    # desktop finds the same faces in these pictures; see photos/README.md).
    add("faces_group_of_four.jpg", min_faces=4, same_people_as=["1027.jpg", "823.jpg", "832.jpg", "64.jpg"])

    # ---------------------------------------------------------------- sizes and broken files
    big = Image.open(DEMO / "906.jpg").convert("RGB")
    big.resize((8000, round(8000 * big.height / big.width)), Image.LANCZOS).save(OUT / "huge_8000px_mountains.jpg", quality=85)
    add("huge_8000px_mountains.jpg", tags=["mountains"])
    pano = Image.open(DEMO / "1043.jpg").convert("RGB")
    pano.resize((6000, 1000), Image.LANCZOS).save(OUT / "panorama_6000x1000.jpg", quality=85)
    add("panorama_6000x1000.jpg", ok=True)
    Image.new("RGB", (8, 8), (220, 30, 30)).save(OUT / "tiny_8px.png")
    add("tiny_8px.png", ok=True)
    raw = (DEMO / "553.jpg").read_bytes()
    (OUT / "broken_truncated.jpg").write_bytes(raw[: len(raw) // 3])
    add("broken_truncated.jpg", broken=True)
    shutil.copy(DEMO / "237.jpg", OUT / "duplicate_dog.jpg")
    add("duplicate_dog.jpg", folder="Download", tags=["dog"], same_as="237.jpg")

    # ---------------------------------------------------------------- more text, for searches.json
    cafe = ["BLUE TOKAI COFFEE", "Indiranagar, Bengaluru", "", "Cappuccino        220.00",
            "Almond Croissant  180.00", "Cold Brew         240.00", "", "Subtotal          640.00",
            "GST 5%             32.00", "TOTAL             672.00", "", "Paid by UPI", "Thank you, visit again!"]
    im = Image.new("RGB", (720, 1100), "white")
    lines_on(im, cafe, font("Arial.ttf", 40), (60, 60), "black", gap=1.75)
    im.save(OUT / "receipt_cafe.jpg", quality=92)
    add("receipt_cafe.jpg", text=["BLUE TOKAI COFFEE", "Cappuccino"])
    im = Image.new("RGB", (1080, 2280), (245, 245, 247))
    d = ImageDraw.Draw(im)
    d.rectangle([0, 0, 1080, 160], fill=(30, 30, 32))
    d.text((40, 60), "Messages", fill="white", font=font("Arial.ttf", 56))
    y = 260
    for msg, left in [("Are we still on for dinner tonight?", True), ("Yes! Table booked at 8 pm at Toit", False),
                      ("Perfect, see you there", True), ("Don't forget the passport for the visa appointment", False)]:
        x = 40 if left else 300
        d.rounded_rectangle([x, y, x + 740, y + 150], 30, fill=(255, 255, 255) if left else (52, 120, 246))
        d.text((x + 30, y + 45), msg[:30], fill="black" if left else "white", font=font("Arial.ttf", 40))
        y += 200
    im.save(OUT / "Screenshot_chat.png")
    add("Screenshot_chat.png", folder="Pictures/Screenshots", text=["Perfect, see you there"])
    im = Image.new("RGB", (1600, 1000), (40, 90, 60))
    d = ImageDraw.Draw(im)
    d.text((140, 300), "NO PARKING", fill="white", font=font("Arial.ttf", 200))
    d.text((180, 600), "Towing in effect 24 hours", fill=(255, 230, 120), font=font("Arial.ttf", 90))
    im.save(OUT / "sign_parking.jpg", quality=90)
    add("sign_parking.jpg", text=["NO PARKING"])

    # ---------------------------------------------------------------- a video: a dog, then the sea
    if shutil.which("ffmpeg"):
        subprocess.run([
            "ffmpeg", "-y", "-loglevel", "error",
            "-loop", "1", "-t", "3", "-i", str(DEMO / "1025.jpg"), "-loop", "1", "-t", "3", "-i", str(DEMO / "1052.jpg"),
            "-filter_complex", "[0]scale=640:480,setsar=1[a];[1]scale=640:480,setsar=1[b];[a][b]concat=n=2:v=1[v]",
            "-map", "[v]", "-c:v", "libx264", "-pix_fmt", "yuv420p", str(OUT / "clip_dog_sea.mp4"),
        ], check=True)
        add("clip_dog_sea.mp4", tags=["dog"])

    (OUT / "expected.json").write_text(json.dumps(expected, indent=1, ensure_ascii=False))
    print(f"{len(expected)} pictures and videos in {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    sys.exit(main())
