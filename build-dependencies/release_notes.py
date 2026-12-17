"""Render a GitHub release draft using the repository changelog."""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
REPO = "https://github.com/JunkSphere/castle-telemetry"
HEADING = re.compile(r"^## (\d+\.\d+\.\d+)(?: \(unreleased\))?$", re.M)


def render(version, history, template):
    sections = HEADING.split(history)
    entries = dict(zip(sections[1::2], sections[2::2]))
    if version not in entries or len(entries) != len(sections) // 2:
        raise ValueError(f"Expected one changelog entry for {version}")
    if template.count("<!-- version-history -->") != 1:
        raise ValueError("Missing or duplicate changelog marker")
    def number(v):
        return tuple(map(int, v.split(".")))

    body = [f"## Changes in {version}", entries[version].strip()]
    earlier = [v for v in entries if (0, 7, 7) <= number(v) < number(version)]
    if earlier:
        body.append("## Earlier versions")
    for v in sorted(earlier, key=number, reverse=True):
        body.append(f"<details>\n<summary>Castle Telemetry {v}</summary>\n\n"
                    f"{entries[v].strip()}\n\n</details>")
    tag = f"v{version}"
    asset = ("castle-telemetry-setup.exe" if number(version) >= (0, 9, 0)
             else "castle-telemetry-windows.zip")
    download = f"{REPO}/releases/download/{tag}/{asset}"
    result = template.replace("# Castle Telemetry for Windows",
                              f"## Castle Telemetry {version} for Windows\n\n"
                              f"[Download for Windows]({download})", 1)
    for doc in ("CHANGELOG.md", "START_HERE.md", "FEATURES.md"):
        result = result.replace(f"]({doc})", f"]({REPO}/blob/{tag}/{doc})")
    return result.replace("<!-- version-history -->", "\n\n".join(body))


if __name__ == "__main__":
    print(render(sys.argv[1], (ROOT / "CHANGELOG.md").read_text(encoding="utf-8"),
                 (ROOT / "RELEASE_NOTES.md").read_text(encoding="utf-8")).rstrip())
