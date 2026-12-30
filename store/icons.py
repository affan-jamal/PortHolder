"""Draws the app icon and the pictures for the Store package. Needs Pillow; only run it to change the artwork."""
from pathlib import Path
from PIL import Image, ImageDraw

HERE = Path(__file__).parent
WHITE, TOP, BOTTOM = "#FFFFFF", (74, 135, 240), (36, 88, 196)  # around the accent in rust/src/paint.rs


def icon(size):
    """The plug from the window on the accent colour. Laid out on 32 units, and drawn larger first so its edges come out smooth."""
    k = max(8, 512 // size) * size / 32
    side = round(32 * k)
    light = Image.new("RGBA", (1, 256))
    for y in range(256):
        light.putpixel((0, y), tuple(round(a + (b - a) * y / 255) for a, b in zip(TOP, BOTTOM)) + (255,))
    mask = Image.new("L", (side, side))
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, side - 1, side - 1], 7 * k, 255)
    image = Image.composite(light.resize((side, side)), Image.new("RGBA", (side, side)), mask)
    draw = ImageDraw.Draw(image)
    # The same shape as Canvas::plug, and a little larger where there are few pixels.
    big = (0.82 if size <= 24 else 0.7) * k

    def part(x, y, w, h, r):
        left, top = 16 * k + x * big, 16 * k + y * big
        draw.rounded_rectangle([left, top, left + w * big - 1, top + h * big - 1], r * big, WHITE)

    part(-8, -16, 4, 12, 1)
    part(4, -16, 4, 12, 1)
    part(-12, -7, 24, 15, 7.5)
    part(-12, -7, 24, 6, 1)
    part(-2, 6, 4, 10, 1)
    return image.resize((size, size), Image.LANCZOS)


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
