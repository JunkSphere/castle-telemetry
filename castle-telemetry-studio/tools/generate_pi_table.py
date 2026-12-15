"""Regenerate the standard Blowfish initialization words without a crypto package."""
from decimal import Decimal, localcontext
from pathlib import Path

with localcontext() as ctx:
    ctx.prec = 10200
    # Gauss–Legendre iteration, with extra decimal digits for truncation.
    a, b, t, power = Decimal(1), Decimal("0.5").sqrt(), Decimal("0.25"), 1
    for _ in range(15):
        mid = (a + b) / 2
        b = (a * b).sqrt()
        t -= power * (a - mid) ** 2
        a = mid
        power *= 2
    fraction = (a + b) ** 2 / (4*t) - 3
    n = 4 * (18 + 4 * 256)
    table = int(fraction * (1 << (8*n))).to_bytes(n, 'big')
    assert table.hex().startswith("243f6a8885a308d3") and table.hex().endswith("3ac372e6")
    (Path(__file__).resolve().parents[1] / 'src' / 'artwork' / 'pi.bin').write_bytes(table)
