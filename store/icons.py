"""Draws the app icon and the pictures for the Store package. Needs Pillow; only run it to change the artwork."""
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).parent
TOP, BOTTOM = (58, 160, 255), (34, 72, 214)
FRAME, INSIDE, GOLD, GREEN, AMBER = "#FFFFFF", "#10255E", "#FFC933", "#3DE08A", "#FFC933"  # as in Canvas::port


def port(draw, x, y, unit, frame, inside, snap=0):
    """A network port from the front: a wide opening with a narrow step below. The same shape as Canvas::port."""

    def part(left, top, w, h, r, colour):
        edges = [x + left * unit, y + top * unit, x + (left + w) * unit, y + (top + h) * unit]
        if snap:
            edges = [round(e / snap) * snap for e in edges]
        draw.rounded_rectangle([edges[0], edges[1], edges[2] - 1, edges[3] - 1], r * unit, colour)

    part(-10, -9, 20, 13.5, 2, frame)
    part(-5.5, 2, 11, 7, 1.6, frame)
    part(-8, -7, 16, 9.5, 0.6, inside)
    part(-3.6, 2, 7.2, 5, 0.6, inside)
    return part


def icon(size):
    """The port on the accent colour. Laid out on 32 units, and drawn larger first so its edges come out smooth."""
    k = max(8, 512 // size) * size / 32
    side = round(32 * k)
    pixel = side // size
    light = Image.new("RGBA", (1, 256))
    for y in range(256):
        light.putpixel((0, y), tuple(round(a + (b - a) * y / 255) for a, b in zip(TOP, BOTTOM)) + (255,))
    mask = Image.new("L", (side, side))
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, side - 1, side - 1], 7 * k, 255)
    image = Image.composite(light.resize((side, side)), Image.new("RGBA", (side, side)), mask)
    draw = ImageDraw.Draw(image)
    middle, small = 16 * k, size <= 32
    # A little larger where there are few pixels, with every edge on a whole one.
    unit = (1.2 if size <= 24 else 1.08) * k
    part = port(draw, middle, middle, unit, FRAME, INSIDE, pixel if small else 0)
    if small:
        count, gap = 4 if size > 24 else 3, 1 if size < 20 else 2
        left, top = size // 2 - (count * (2 + gap) - gap) // 2, round((middle - 7 * unit) / pixel)
        for i in range(count):
            x, y = (left + i * (2 + gap)) * pixel, top * pixel
            draw.rectangle([x, y, x + 2 * pixel - 1, y + round(5 * unit / pixel) * pixel - 1], fill=GOLD)
    else:
        for x in PINS:
            part(x, -7, 2.2, 6, 0.4, GOLD)
    if size >= 24:  # below that they are only specks
        part(-10, 6.2, 2.8, 2.8, 1.4, GREEN)
        part(7.2, 6.2, 2.8, 2.8, 1.4, AMBER)
    return image.resize((size, size), Image.LANCZOS)


PINS = (-7.1, -3.1, 0.9, 4.9)


def for_menu_bar(filled):
    """The Mac colours it, so only what is see-through counts. 18 points, for screens with two pixels a point."""
    big = Image.new("L", (36 * 8, 36 * 8))
    draw = ImageDraw.Draw(big)
    part = port(draw, 144, 144, 12.8, 255, 255 if filled else 0)
    for x in PINS:
        part(x, -7, 2.2, 6, 0.4, 0 if filled else 255)
    image = Image.new("RGBA", (36, 36))
    image.putalpha(big.resize((36, 36), Image.LANCZOS))
    return image


def on_canvas(size, part):
    """The icon in the middle of a see-through square."""
    image, drawn = Image.new("RGBA", (size, size)), icon(round(size * part))
    image.paste(drawn, ((size - drawn.width) // 2,) * 2)
    return image


if __name__ == "__main__":
    sizes = [16, 20, 24, 32, 40, 48, 64, 256]
    pictures = [icon(s) for s in sizes]
    pictures[-1].save(HERE.parent / "rust" / "app.ico", sizes=[(s, s) for s in sizes], append_images=pictures[:-1])
    assets = HERE / "assets"
    assets.mkdir(exist_ok=True)
    for scale in (100, 200, 400):
        icon(44 * scale // 100).save(assets / f"Square44x44Logo.scale-{scale}.png")
        on_canvas(150 * scale // 100, 0.5).save(assets / f"Square150x150Logo.scale-{scale}.png")
        icon(50 * scale // 100).save(assets / f"StoreLogo.scale-{scale}.png")
    for size in (16, 24, 32, 48, 256):
        for form in ("", "_altform-unplated", "_altform-lightunplated"):
            icon(size).save(assets / f"Square44x44Logo.targetsize-{size}{form}.png")
    icon(300).save(HERE / "listing-logo-300.png")
    on_canvas(1024, 0.8).save(HERE.parent / "mac" / "icon.png")  # the Mac wants a margin around it
    for_menu_bar(False).save(HERE.parent / "mac" / "bar.png")
    for_menu_bar(True).save(HERE.parent / "mac" / "bar-on.png")
