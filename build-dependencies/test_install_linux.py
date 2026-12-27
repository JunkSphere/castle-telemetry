"""Offline integration tests for the standalone Linux installer."""

import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch
from urllib.error import HTTPError
import zipfile


PACK = "castle-test.cctpack"
DATA = b"test resource pack\n" * 64


def digest(data):
    return hashlib.sha256(data).hexdigest()


def studio_archive(contents=DATA):
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tar:
        for name in ("castle-telemetry-studio", "Studio.png", "NOTICES.txt"):
            entry = tarfile.TarInfo("Castle-Telemetry-Studio/" + name)
            entry.mode = 0o755 if name == "castle-telemetry-studio" else 0o644
            entry.size = len(contents)
            tar.addfile(entry, io.BytesIO(contents))
    return buf.getvalue()


class InstallerTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        home = Path(tmp.name)
        env = patch.dict(os.environ, HOME=str(home))
        env.start()
        self.addCleanup(env.stop)
        for key in ("CT_PACK_DIR", "XDG_DATA_HOME"):
            os.environ.pop(key, None)
        self.launcher = home / ".local/bin/castle-telemetry-studio"
        self.packs = home / ".local/share/castletelemetrystudio/resource_packs"

        path = Path(__file__).resolve().parents[1] / "install-linux.py"
        spec = importlib.util.spec_from_file_location("install_linux", path)
        self.install = importlib.util.module_from_spec(spec)
        with patch.dict(sys.modules, {spec.name: self.install}):
            spec.loader.exec_module(self.install)
        self.studio = studio_archive()
        self.pages = [[self.native_release("1.0.6")]]
        self.studio_requests = []
        self.install.urlopen = self.urlopen
        self.full_zip = False
        self.zip_requests = []
        self.release()

    def native_release(self, version, revision=1, **fields):
        tag = f"v{version}" + (f"-desktop.{revision}" if revision is not None else "")
        name = f"castle-telemetry-studio-v{version}-linux-x86_64.tar.gz"
        asset = dict(name=name, state="uploaded", digest="sha256:" + digest(self.studio),
                     browser_download_url=f"https://github.com/JunkSphere/castle-telemetry/"
                                          f"releases/download/{tag}/{name}")
        release = dict(tag_name=tag, draft=False, prerelease=revision is not None,
                       published_at="2026-03-01T00:00:00Z", assets=[asset])
        release.update(fields)
        return release

    def release(self, name=PACK, checksum=digest(DATA)):
        buf = io.BytesIO()
        files = []
        with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as archive:
            for kind, filename, data in (("dll", "unused.dll", b"dll"), ("pack", name, DATA)):
                archive.writestr(filename, data)
                info = archive.getinfo(filename)
                files.append(dict(kind=kind, name=filename, size=info.file_size,
                                  compressed=info.compress_size,
                                  sha256=checksum if kind == "pack" else digest(data),
                                  offset=info.header_offset + 30 + len(filename.encode())))
        self.windows = buf.getvalue()
        self.index = json.dumps(dict(schema=1, version="1.0.5", files=files,
                                     zip_size=len(self.windows),
                                     zip_sha256=digest(self.windows))).encode()
        self.hashes = json.dumps({name: checksum}).encode()
        self.start = files[-1]["offset"]
        self.end = self.start + files[-1]["compressed"] - 1

    def urlopen(self, request, timeout):
        self.assertEqual(request.get_method(), "GET")
        url = request.full_url
        status, headers = 200, {}
        if url.startswith("https://api.github.com/repos/JunkSphere/castle-telemetry/releases?"):
            page = int(url.split("?per_page=100&page=")[1])
            releases = self.pages[page - 1]
            if isinstance(releases, int):
                raise HTTPError(url, releases, "Rate limited", {}, None)
            data = json.dumps(releases).encode()
            if page < len(self.pages):
                headers["Link"] = f'<{self.install.RELEASES_API}?page={page + 1}>; rel="next"'
        elif url.endswith(".tar.gz"):
            self.studio_requests.append(url)
            data = self.studio
        elif url.endswith("/releases/latest/download/castle-telemetry-installed.json"):
            data = self.index
        elif url.endswith("/build-dependencies/packs.json"):
            data = self.hashes
        elif url.endswith("/castle-telemetry-windows.zip"):
            self.zip_requests.append(request.get_header("Range"))
            data = self.windows
            if not self.full_zip:
                status = 206
                headers["Content-Range"] = f"bytes {self.start}-{self.end}/{len(data)}"
                data = data[self.start:self.end + 1]
        else:
            self.fail(f"Unexpected download: {url}")
        headers["Content-Length"] = str(len(data))
        response = io.BytesIO(data)
        response.status, response.headers, response.url = status, headers, url
        return response

    def test_install_and_rerun_preserves_custom_pack(self):
        self.install.main()
        self.assertTrue(os.access(self.launcher, os.X_OK))
        self.assertEqual(self.launcher.read_bytes(), DATA)
        self.assertEqual((self.packs / PACK).read_bytes(), DATA)
        self.assertFalse((self.packs / "unused.dll").exists())
        custom = self.packs / "custom.cctpack"
        custom.write_bytes(b"local")
        self.studio = studio_archive(b"updated Studio")
        self.pages[0].append(self.native_release("1.0.10"))
        self.install.main()
        self.assertEqual(self.launcher.read_bytes(), b"updated Studio")
        self.assertEqual(self.studio_requests,
                         [release["assets"][0]["browser_download_url"] for release in self.pages[0]])
        self.assertEqual(custom.read_bytes(), b"local")
        self.assertEqual((self.packs / PACK).read_bytes(), DATA)
        self.assertEqual(self.zip_requests, [f"bytes={self.start}-{self.end}"])

    def test_numeric_version_and_revision_across_pages(self):
        latest = self.native_release("1.10.1", revision=12)
        self.pages = [
            [self.native_release("1.9.99", revision=None),
             self.native_release("1.10.1", revision=3)],
            [latest, self.native_release("1.10.0", revision=42)],
        ]
        self.assertEqual(self.install.studio_release(),
                         ("1.10.1", latest["assets"][0]["browser_download_url"], digest(self.studio)))

    def test_stable_wins_tie(self):
        stable = self.native_release("1.0.6", revision=None)
        self.pages[0].append(stable)
        self.assertEqual(self.install.studio_release()[1], stable["assets"][0]["browser_download_url"])

    def test_ignore_drafts_unpublished_and_unrelated_assets(self):
        self.pages[0].extend([
            self.native_release("2.0.0", draft=True),
            self.native_release("1.5.0", published_at=None),
            self.native_release("1.2.0", tag_name="v1.2.0-beta.1"),
            self.native_release("1.0.9", revision=None, assets=[
                {"name": "castle-telemetry-v1.0.9-linux-x86_64.tar.gz"},
                {"name": "castle-telemetry-studio-v1.0.9-linux-arm64.tar.gz"},
                {"name": "castle-telemetry-studio-v1.0.9-linux-x86_64.tar.gz.sha256"},
                {"name": "castle-telemetry-studio-v1.0.8-linux-x86_64.tar.gz"},
            ]),
        ])
        self.install.main()
        self.assertEqual(self.studio_requests, [
            "https://github.com/JunkSphere/castle-telemetry/releases/download/"
            "v1.0.6-desktop.1/castle-telemetry-studio-v1.0.6-linux-x86_64.tar.gz"
        ])

    def test_no_native_release(self):
        self.pages = [[self.native_release("1.0.6", draft=True)]]
        self.assert_rejected()
        self.assertFalse(self.studio_requests)

    def test_invalid_newest_asset_does_not_downgrade(self):
        for change in (dict(state="starter"), dict(browser_download_url="https://example.org/archive"),
                       dict(digest=None), dict(digest="sha256:1234"), dict(digest="md5:" + "0" * 64)):
            with self.subTest(change=change):
                newest = self.native_release("1.0.7")
                newest["assets"][0].update(change)
                self.pages = [[self.native_release("1.0.6"), newest]]
                self.assert_rejected()
                self.assertFalse(self.studio_requests)

    def test_rate_limit_after_first_page_does_not_downgrade(self):
        for code in (403, 429):
            with self.subTest(code=code):
                self.pages = [[self.native_release("1.0.6")], code]
                with self.assertRaisesRegex(ValueError, "rate-limited"):
                    self.install.main()
                self.assertFalse(self.studio_requests)
                self.assertFalse(os.path.lexists(self.launcher))

    def test_xdg_and_explicit_pack_folder_with_spaces(self):
        data = Path.home() / "my data"
        packs = Path.home() / "selected packs"
        with patch.dict(os.environ, XDG_DATA_HOME=str(data), CT_PACK_DIR=str(packs)):
            self.install.main()
        self.assertEqual((packs / PACK).read_bytes(), DATA)
        self.assertFalse(self.packs.exists())
        desktop = (data / "applications/castle-telemetry-studio.desktop").read_text()
        self.assertIn(f'Exec="{self.launcher.resolve()}" %f', desktop)

    def test_leave_conflicting_pack_intact(self):
        self.packs.mkdir(parents=True)
        original = self.packs / PACK
        original.write_bytes(b"custom")
        with self.assertRaisesRegex(ValueError, "Different file"):
            self.install.main()
        self.assertEqual(original.read_bytes(), b"custom")
        self.assertFalse(self.launcher.exists())

    def previous_pack(self):
        self.packs.mkdir(parents=True)
        path = self.packs / PACK
        path.write_bytes(b"previous")
        self.install.PACK_UPGRADES = {PACK: (digest(b"previous"), digest(DATA))}
        return path

    def test_pack_upgrade_and_rerun(self):
        path = self.previous_pack()
        custom = self.packs / "custom.cctpack"
        custom.write_bytes(b"local")
        with path.open("rb") as old, patch("sys.stdout", new_callable=io.StringIO) as log:
            self.install.main()
            self.assertEqual(old.read(), b"previous")
            self.assertEqual(path.read_bytes(), DATA)
            self.assertIn("(1 new)", log.getvalue())
            self.install.main()
            self.assertIn("(0 new)", log.getvalue())
        self.assertEqual(self.zip_requests, [f"bytes={self.start}-{self.end}"])
        self.assertEqual(custom.read_bytes(), b"local")

    def test_pack_upgrade_rejects_other_replacement(self):
        path = self.previous_pack()
        self.release(checksum=digest(b"other"))
        with self.assertRaisesRegex(ValueError, "Different file"):
            self.install.main()
        self.assertFalse(self.zip_requests)
        self.assertEqual(path.read_bytes(), b"previous")

    def test_bad_upgrade_keeps_previous_pack(self):
        path = self.previous_pack()
        self.install.PACK_UPGRADES[PACK] = (digest(b"previous"), "0" * 64)
        self.release(checksum="0" * 64)
        with self.assertRaisesRegex(ValueError, "Checksum failed"):
            self.install.main()
        self.assertEqual(path.read_bytes(), b"previous")

    def test_pack_replaced_during_download(self):
        path = self.previous_pack()
        fetch = self.install.fetch_packs

        def concurrent_change(*args):
            fetch(*args)
            path.write_bytes(b"local")

        self.install.fetch_packs = concurrent_change
        with self.assertRaisesRegex(ValueError, "changed during download"):
            self.install.main()
        self.assertEqual(path.read_bytes(), b"local")

    def test_pack_symlink_rejected_even_with_matching_bytes(self):
        path = self.previous_pack()
        target = path.rename(self.packs / "custom.cctpack")
        path.symlink_to(target)
        for data in (b"previous", DATA):
            target.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "Different file"):
                self.install.main()
            self.assertEqual(path.readlink(), target)
            self.assertEqual(target.read_bytes(), data)
        self.assertFalse(self.zip_requests)

    def test_do_not_replace_unrelated_launcher(self):
        self.launcher.parent.mkdir(parents=True)
        self.launcher.write_bytes(b"portable")
        with self.assertRaisesRegex(ValueError, "launcher"):
            self.install.main()
        self.assertEqual(self.launcher.read_bytes(), b"portable")
        self.assertFalse(self.packs.exists())

    def test_server_ignores_range(self):
        self.full_zip = True
        self.install.main()
        self.assertEqual((self.packs / PACK).read_bytes(), DATA)

    def assert_rejected(self):
        with self.assertRaises((RuntimeError, ValueError, SystemExit)):
            self.install.main()
        self.assertFalse(os.path.lexists(self.launcher))
        self.assertFalse((self.packs / PACK).exists())

    def test_bad_studio_checksum(self):
        self.studio += b"corrupted"
        self.assert_rejected()
        self.assertTrue(self.studio_requests)

    def test_bad_pack_checksum(self):
        self.release(checksum="0" * 64)
        self.assert_rejected()
        self.assertTrue(self.zip_requests)

    def test_path_traversal(self):
        self.release(name="../" + PACK)
        self.assert_rejected()
        self.assertFalse((self.packs.parent / PACK).exists())


if __name__ == "__main__":
    unittest.main()
