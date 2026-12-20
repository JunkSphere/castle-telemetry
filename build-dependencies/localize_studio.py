"""Wrap new static Rust GUI captions in the Studio translation lookup.

Run after adding rows to src/gui/i18n.tsv. This is a source maintenance tool,
not a build step. Review the generated diff before committing. It ignores
keys, data, format strings and recorder/analysis code.
"""
import argparse
import json
import re
from pathlib import Path

SRC = Path(__file__).resolve().parents[1] / "castle-telemetry-studio/src"
TABLE = SRC / "gui/i18n.tsv"
CALL = "crate::gui::i18n::tr"
LITERAL = re.compile(r'"(?:[^"\\\n]|\\.)*"')
WIDGET = re.compile(
    r"(?:\.(?:label|small|strong|heading|button|small_button|weak|link|text|hint_text|"
    r"set_title|add_filter|menu_button|on_hover_text|on_disabled_hover_text|selected_text|"
    r"collapsing|hyperlink_to|left_text|radio|heading|monospace)\(\s*|"
    r"\b(?:Button|RichText|MenuButton|CollapsingHeader|Window|Label|Hyperlink)::new\(\s*|"
    r"\bComboBox::from_label\(\s*|"
    r"(?:\.(?:checkbox|toggle_value|selectable_label|selectable_value|radio_value|colored_label|select_value)|"
    r"\b(?:Button::selectable|Checkbox::new|toolbar_menu|(?:reset|defaults)::(?:compact|button|compact_checkbox|checkbox)))"
    r"\([^;\x22{}]{0,155},\s*)$"
)

def mask_test_blocks(src):
    # Top-level unit tests and test modules follow rustfmt's indentation.
    # Replacing the regions with spaces retains byte positions in the input.
    return re.sub(
        r'^#\[(?:cfg\(test\)|test)\]\s*?(?:#\[[^\n]+\]\s*)*(?:pub )?(?:mod|fn) [^;{]*?\{.*?^\}',
        lambda m: ' ' * len(m[0]), src, flags=re.M | re.S,
    )

def translate(text, entries):
    masked = mask_test_blocks(text)
    out = []
    start = 0
    for m in LITERAL.finditer(masked):
        if not WIDGET.search(masked[max(0, m.start() - 240):m.start()]):
            continue
        prefix = masked[masked.rfind('\n', 0, m.start()) + 1:m.start()]
        if '//' in prefix or '#[' in prefix:
            continue
        try:
            key = json.loads(m[0])
        except ValueError:
            continue
        if key not in entries or '{' in key or '}' in key:
            continue
        out.extend((text[start:m.start()], f'{CALL}({m[0]})'))
        start = m.end()
    out.append(text[start:])
    return ''.join(out)

def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument('--check', action='store_true')
    args.add_argument('--catalogue', type=Path, default=TABLE)
    args = args.parse_args()
    entries = set()
    for line in args.catalogue.read_text(encoding='utf8').splitlines():
        if line and not line.startswith('#'):
            key, *translations = line.split('\t')
            if key in entries or len(translations) != 13:
                raise ValueError(f"Check translation columns or duplicate key {key!r}")
            entries.add(key)
    modified = 0
    for file in [SRC / 'gui.rs', *sorted((SRC / 'gui').rglob('*.rs'))]:
        if file.name in {'i18n.rs', 'setup.rs'}:
            continue
        before = file.read_text(encoding='utf8')
        after = translate(before, entries)
        if after == before:
            continue
        print(file.relative_to(SRC), after.count(CALL) - before.count(CALL))
        modified += 1
        if not args.check:
            file.write_text(after, encoding='utf8')
    print(f"{len(entries)} entries, {modified} source files changed")
    if args.check and modified:
        raise SystemExit(1)

if __name__ == '__main__':
    main()
