"""Rebuild Studio's bundled CJK fallback fonts after editing i18n.tsv.

Use fonttools==4.61.1 and NotoSansCJK-Regular.ttc 2.004 (fonts-noto-cjk
on Debian). Run with --check to compare with the committed .otf files.
These fonts and their notice are shipped with Studio. Neither the collection
nor FontTools is needed to compile or run Studio.
"""
import argparse
import hashlib
from io import BytesIO
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

STUDIO = Path(__file__).resolve().parents[1] / "castle-telemetry-studio"
GUI = STUDIO / "src/gui"
DEFAULT_FONT = Path("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc")
SHA256 = "b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a"
COLUMNS = "en-GB en-US es pt fr de ru zh-CN it ja ko zh-TW pt-BR es-419".split()
PICKER = "简体中文 日本語 한국어 繁體中文"
# The JP face includes Hangul. Chinese UI labels use the appropriate regional
# Han outlines from the SC and TC faces, even for the same Unicode scalar.
FACES = {"JP": (0, ("ja", "ko")), "SC": (2, ("zh-CN",)), "TC": (3, ("zh-TW",))}


def read_catalogue(path):
    chars = {code: set() for code in COLUMNS}
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        row = line.split("\t")
        if len(row) != len(COLUMNS):
            raise ValueError(f"{path}:{number} expected {len(COLUMNS)} columns, got {len(row)}")
        for code, value in zip(COLUMNS, row):
            chars[code].update(value)
    return chars


def rename(font, region):
    family = f"Studio {region}"
    ps = f"Studio{region}-Regular"
    names = {1: family, 2: "Regular", 3: f"2.004;{ps}", 4: f"{family} Regular", 6: ps}
    for key, value in names.items():
        font["name"].setName(value, key, 3, 1, 0x409)
    cff = font["CFF "].cff
    cff.fontNames[0] = ps
    top = cff.topDictIndex[0]
    top.FamilyName = family
    top.FullName = names[4]
    for fd in top.FDArray:
        fd.FontName = ps + "-" + fd.FontName.rsplit("-", 1)[-1]


def build(font_path, region, chars):
    face, codes = FACES[region]
    wanted = set(PICKER)
    for code in codes:
        if not chars[code]:
            raise ValueError(f"Empty catalogue column for {code}")
        wanted.update(chars[code])
    points = {ord(char) for char in wanted}
    with TTFont(font_path, fontNumber=face, recalcTimestamp=False) as font:
        available = font.getBestCmap()
        missing = points.difference(available)
        if missing:
            raise ValueError(f"Source font lacks {region} characters {sorted(map(chr, missing))!r}")
        # Keep common punctuation and native syllabaries, including kana
        # used in names outside the fixed labels. Limit Han and precomposed
        # Hangul syllables to the catalogue to keep the executable small.
        extra = [(0x3000, 0x3040), (0xFF01, 0xFF61)]
        if region == "JP":
            extra += [(0x3040, 0x3100), (0x3130, 0x3190), (0x31F0, 0x3200), (0xFF61, 0xFFA0)]
        if region == "TC":
            extra += [(0x3100, 0x3130), (0x31A0, 0x31C0)]
        for lo, hi in extra:
            points.update(n for n in range(lo, hi) if n in available)

        options = subset.Options()
        options.name_IDs = list(range(15))  # Preserve author, copyright and OFL metadata.
        options.name_languages = [0x409]
        options.drop_tables += ["BASE", "GDEF", "GPOS", "GSUB", "VORG", "vhea", "vmtx"]
        options.layout_features = []
        options.hinting = False
        options.ignore_missing_unicodes = False
        sub = subset.Subsetter(options=options)
        sub.populate(unicodes=sorted(points))
        sub.subset(font)
        rename(font, region)
        output = BytesIO()
        font.save(output)

    # Reopen the actual serialized bytes, including the CFF dictionaries.
    with TTFont(output) as result:
        name = result["name"]
        cff = result["CFF "].cff
        top = cff.topDictIndex[0]
        ps = f"Studio{region}-Regular"
        if (not points.issubset(result.getBestCmap())
                or name.getDebugName(6) != ps or not name.getDebugName(13)
                or cff.fontNames != [ps] or top.FamilyName != f"Studio {region}"
                or any(not fd.FontName.startswith(ps + "-") for fd in top.FDArray)):
            raise ValueError(f"Invalid Studio {region} subset")
    return output.getvalue()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--font", type=Path, default=DEFAULT_FONT)
    parser.add_argument("--catalogue", type=Path, default=GUI / "i18n.tsv")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if hashlib.sha256(args.font.read_bytes()).hexdigest() != SHA256:
        parser.error(f"Expected NotoSansCJK-Regular.ttc 2.004 with SHA-256 {SHA256}")
    chars = read_catalogue(args.catalogue)
    outputs = {GUI / "fonts" / f"Studio{r}.otf": build(args.font, r, chars) for r in FACES}
    for path, data in outputs.items():
        if args.check:
            if not path.is_file() or path.read_bytes() != data:
                raise SystemExit(f"Missing or stale font {path.name}")
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        print(f"{path.name}  {len(data):,} bytes  {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
