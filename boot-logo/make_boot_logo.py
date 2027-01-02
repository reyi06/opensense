"""zwcxi's boot logo: the Dune Rise wordmark alone, white on black, animated as a title card.

The letters track in from wide spacing, each rising and fading in left to right, a glint crosses
them, it holds, then drifts apart a touch while fading to black and loops.

768x432, 133 frames x 30 ms (4.0 s, the fastest GIF timing the boot logo accepts), exact 256-step
gray palette and no dither, so edges stay sharp.
Run: python make_boot_logo.py
Writes zwcxi-boot.gif, preview.png and contact-sheet.png next to this script.
"""

import math
import os

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

W, H = 768, 432
S = 4  # supersample: draw at 3072x1728, reduce to 768x432
TARGET_SECONDS = 10.0  # the whole 4.0 s timeline is stretched to this
SPEED = 4.0 / TARGET_SECONDS
DELAY_MS = 30
FRAMES = int(round(TARGET_SECONDS * 1000 / DELAY_MS))

HERE = os.path.dirname(os.path.abspath(__file__))
FONT = os.path.join(HERE, "fonts", "Dune_Rise.ttf")

WORD = "zwcxi"
FONT_SIZE = 150
TRACKING_FINAL = 10.0
TRACKING_START = 24.0
CENTER_Y = 216.0  # optical centre of the glyphs

# timing (seconds)
T_TRACK = (0.15, 1.55)
T_LETTERS = 0.18
STAGGER = 0.065
LETTER_DUR = 0.60
T_GLINT = (1.95, 2.55)
T_HOLD_END = 3.15
T_EXIT = (3.15, 3.75)

font = ImageFont.truetype(FONT, FONT_SIZE * S)
advances = [font.getlength(ch) for ch in WORD]


def ease_out_cubic(p: float) -> float:
    p = min(1.0, max(0.0, p))
    return 1 - (1 - p) ** 3


def ease_out_expo(p: float) -> float:
    p = min(1.0, max(0.0, p))
    return 1.0 if p >= 1.0 else 1 - 2 ** (-10 * p)


def ease_in_out(p: float) -> float:
    p = min(1.0, max(0.0, p))
    return p * p * (3 - 2 * p)


def ease_in_cubic(p: float) -> float:
    p = min(1.0, max(0.0, p))
    return p ** 3


def progress(t: float, span) -> float:
    a, b = span
    return min(1.0, max(0.0, (t - a) / (b - a)))


# --- vertical placement: centre the glyph block on CENTER_Y ------------------------------------------
_probe = Image.new("L", (W * S, H * S), 0)
_pd = ImageDraw.Draw(_probe)
_x = 0.0
for ch, adv in zip(WORD, advances):
    _pd.text((_x, 200 * S), ch, font=font, fill=255, anchor="la")
    _x += adv + TRACKING_FINAL * S
_box = _probe.getbbox()
GLYPH_TOP = _box[1] / S - 200.0
GLYPH_BOTTOM = _box[3] / S - 200.0
WORD_TOP = CENTER_Y - (GLYPH_TOP + GLYPH_BOTTOM) / 2.0


def layout(t: float):
    settle = ease_out_expo(progress(t, T_TRACK))
    tracking = TRACKING_START + (TRACKING_FINAL - TRACKING_START) * settle
    exit_p = ease_in_cubic(progress(t, T_EXIT))
    tracking += 16.0 * exit_p
    total = sum(a / S for a in advances) + tracking * (len(WORD) - 1)
    x = (W - total) / 2.0
    letters = []
    for i, adv in enumerate(advances):
        local = progress(t, (T_LETTERS + i * STAGGER, T_LETTERS + i * STAGGER + LETTER_DUR))
        alpha = ease_out_cubic(local)
        rise = (1.0 - ease_out_expo(local)) * 13.0  # starts 13 px low, settles up
        letters.append((x, rise - 3.0 * exit_p, alpha))
        x += adv / S + tracking
    return letters, tracking


def word_mask(t: float) -> Image.Image:
    layer = Image.new("L", (W * S, H * S), 0)
    letters, _ = layout(t)
    draw = ImageDraw.Draw(layer)
    for ch, (x, rise, alpha) in zip(WORD, letters):
        fill = max(0, min(255, int(round(255 * alpha))))
        if fill == 0:
            continue
        draw.text((x * S, (WORD_TOP + rise) * S), ch, font=font, fill=fill, anchor="la")
    return layer


def glint_halo(t: float, glyphs: Image.Image) -> Image.Image:
    """A soft diagonal glint crossing the letters: light seen around their edges as it passes."""
    p = progress(t, T_GLINT)
    if p <= 0 or p >= 1 or glyphs.getbbox() is None:
        return Image.new("L", (W * S, H * S), 0)
    e = ease_in_out(p)
    x = -160 + (W + 320) * e
    skew = 0.36
    band = Image.new("L", (W * S, H * S), 0)
    bd = ImageDraw.Draw(band)
    half = 46.0
    for y in range(0, H * S, 8):
        centre = (x + (y / S - CENTER_Y) * skew) * S
        bd.line([(centre - half * S, y), (centre + half * S, y)], fill=255, width=8)
    band = band.filter(ImageFilter.GaussianBlur(16 * S))
    halo = ImageChops.subtract(glyphs.filter(ImageFilter.GaussianBlur(3.2 * S)), glyphs)
    wide = glyphs.filter(ImageFilter.GaussianBlur(9 * S))
    edge = ImageChops.subtract(wide, wide.filter(ImageFilter.MinFilter(5)))
    light = ImageChops.lighter(halo, edge.point(lambda v: int(v * 0.45)))
    return ImageChops.multiply(light, band).point(lambda v: min(255, int(v * 1.9)))


def render(t: float) -> Image.Image:
    glyphs = word_mask(t)
    frame = ImageChops.lighter(glyphs, glint_halo(t, glyphs))

    fade = 1.0
    if t >= T_HOLD_END:
        fade = 1.0 - ease_in_out(progress(t, T_EXIT))
    if fade < 1.0:
        frame = frame.point(lambda v, k=fade: int(v * k))

    small = frame.resize((W, H), Image.Resampling.BOX)
    small = small.resize((W, H), Image.Resampling.LANCZOS)
    return small.point(lambda v: 0 if v < 6 else v)


def gray_palette_image(l: Image.Image) -> Image.Image:
    """L (0..255) -> P with an exact gray ramp: no quantization noise, no dithering."""
    p = Image.frombytes("P", l.size, l.tobytes())
    p.putpalette([v for i in range(256) for v in (i, i, i)])
    return p


def main() -> None:
    frames = [render(i * DELAY_MS / 1000.0 * SPEED) for i in range(FRAMES)]
    pl = [gray_palette_image(f) for f in frames]
    out = os.path.join(HERE, "zwcxi-boot.gif")
    pl[0].save(
        out,
        save_all=True,
        append_images=pl[1:],
        duration=DELAY_MS,
        loop=0,
        optimize=False,
        disposal=1,
    )
    frames[int(2.85 / SPEED / (DELAY_MS / 1000))].save(os.path.join(HERE, "preview.png"))
    picks = [int(t / SPEED / (DELAY_MS / 1000)) for t in (0.2, 0.45, 0.6, 0.8, 1.1, 1.5, 1.9, 2.2, 2.45, 2.9, 3.4, 3.65)]
    sheet = Image.new("L", (W, H * len(picks)), 0)
    for i, idx in enumerate(picks):
        sheet.paste(frames[min(idx, FRAMES - 1)], (0, i * H))
    sheet.save(os.path.join(HERE, "contact-sheet.png"))
    size_mb = os.path.getsize(out) / (1024 * 1024)
    print(f"wrote {out}: {W}x{H}, {FRAMES} frames x {DELAY_MS} ms, {size_mb:.2f} MB")


if __name__ == "__main__":
    main()
