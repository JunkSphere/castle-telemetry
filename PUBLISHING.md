# Publishing Castle Telemetry

Studio reads the latest stable public release of [JunkSphere/castle-telemetry](https://github.com/JunkSphere/castle-telemetry). Keep publishing the installer for new installations, migration from earlier versions and repair. From 0.9.4, both installed and portable Studio copies use the Windows ZIP and its matching index for in-app updates.

## Release assets

| File | 0.8 releases | 0.9 and later | Purpose |
| --- | --- | --- | --- |
| `castle-telemetry-setup.exe` | Omit | Required | Per-user Windows installation, update, repair and uninstall |
| `castle-telemetry-windows.zip` | Required | Required | Versioned binaries, verified packs, notices and optional cc-plugins loader |
| `castle-telemetry-update.json` | Required | Omit | Portable updater’s index of ZIP offsets, sizes and hashes |
| `castle-telemetry-installed.json` | Omit | Required | ZIP offsets, sizes and hashes for Studio verification and in-app updates from 0.9.4 |

**Never attach `castle-telemetry-update.json` to an installer release.** Older portable clients could otherwise patch a 0.8 installation in place and skip Setup. Starting with 0.8.2, Studio can offer a verified installer when it detects a newer 0.9 release. Earlier clients may need to download the installer from the release page.

Use a new stable version for every public build, including pack-only changes. Keep each published asset byte-for-byte identical to the tested build. A changed ZIP requires a new index and a rebuilt installer. GitHub’s SHA-256 release digests protect file integrity within this publishing process. They do not establish an independent publisher signature. Keep personal credentials, game installations and real recordings out of source control.

## Build a draft

1. Update `castle-telemetry-studio/Cargo.toml` and the matching entry in `Cargo.lock`. Update guides, the [changelog](CHANGELOG.md) and [release notes](RELEASE_NOTES.md). Check the [build and test instructions](BUILDING.md).
2. Push the tested changes to `main`. Changes to the Studio manifest trigger **Windows release**. You can also run **Actions → Windows release → Run workflow** on `main`. The workflow skips existing tags or releases.
3. The Linux job restores the pinned resource packs from the previous stable ZIP, runs the Studio tests with synthetic examples, builds the Windows programs and checks the ZIP against its index. For 0.9 and later it stages the index as `castle-telemetry-installed.json`.
4. For installer releases, the Windows job validates the payload, collects published plugin hashes, compiles Setup and tests installation, repair and removal against a disposable game folder. Only the draft job has release write permission. It verifies the build checksums and creates a draft targeting the tested commit.
5. Review the draft tag, commit, changelog, download link and asset list. Test the draft files before selecting **Set as latest release** and **Publish release**. Leave **Set as a pre-release** unticked for a stable release. The workflow does not publish drafts.

### Manual draft

If the workflow cannot reuse a previous release, supply the pinned packs locally and [build the complete release](BUILDING.md). For 0.9 and later, after the local ZIP tests, attach the index under the name `castle-telemetry-installed.json` without editing its contents. Use [Draft a new release](https://github.com/JunkSphere/castle-telemetry/releases/new), a new tag such as `v0.9.0` and the matching title `Castle Telemetry 0.9.0`. Target the tested commit. Attach just the assets in the appropriate column above from the same build. Keep checksum files for verification.

### Changelog and download links

Keep [CHANGELOG.md](CHANGELOG.md) newest first, retaining the archive from 0.7.7. For work in progress use a heading such as `## 0.9.0 (unreleased)`. At release, remove the suffix, add the release date and tag link, and update the index. Keep installation guidance in [RELEASE_NOTES.md](RELEASE_NOTES.md). Run `python build-dependencies/release_notes.py 0.9.0` with the intended version to preview the description. The script links to Setup from 0.9.0 onwards and to the ZIP for earlier versions.

## Verify installation and updates

Use disposable Windows profiles for fresh installs. A first installation resets Studio preferences and, if selected, the recorder INI.

1. Test Studio alone and then with recording enabled in a separate profile. Check the optional loader beside `castle.exe`, the DLL and INI in `plugins`, and the helper in `CastleTelemetry`. Check that existing loaders, unrelated plugins, custom packs and recordings survive.
2. Confirm language selection and Windows Search. Open a sample, verify pack names and try a new capture. Run the installer again to repair a missing application file. Confirm the settings survive repair. Test uninstall and inspect the retained data.
3. After publication, view [the latest release](https://github.com/JunkSphere/castle-telemetry/releases/latest) while signed out. Match the tag and file names to the table above. Drafts and prereleases are invisible to normal update checks.
4. Check the migration from Studio 0.9.3. **Check for updates** should offer **Download and run Setup**. Close Castle Crashers. Check that Studio verifies the installer before starting it and closes only after launch. Cancel once, then complete the upgrade and verify settings, shortcuts and file associations. When migrating from 0.8.2, also check the fresh-start warning.
5. On installed and portable copies running 0.9.4 or newer, check that a missing official pack appears in **Files to update** even on the current release. Choose **Download and install**, restart Studio and confirm the next check reports no changes.
6. For a newer release, verify that Studio fetches just the changed ZIP ranges after approval and checks the full archive if the server ignores the range request. Test **Update game plugins** both ways and check that the INI and unrelated mods survive. Try **Keep backups after updating** and verify the saved copies.

For a 404, check the repository, release visibility and asset names. For a tag or digest mismatch, compare the uploaded assets against the build outputs and GitHub metadata. Preserve published files and issue a new version for corrections.

## Resource packs

To add or replace packs, first attach a ZIP called `resource-packs.zip` to a separate prerelease with a tag such as `packs-0.7.2`. The ZIP should contain just the changed `.cctpack` files in its root or in `resource_packs/`. Commit the matching hashes to `build-dependencies/packs.json` and put the staging tag alone in `build-dependencies/pack-source.txt` with the version change. The workflow verifies all names and hashes and falls back to existing packs in the previous stable ZIP. Remove the staging tag file for the following release once the new packs are in the latest player ZIP. Keep any referenced staging release available for rebuilds.

A custom mod pack stays local by default. To publish a new official mod, first use **Resource packs → Build resource pack from data folder…** and enter a display name ending in the version, such as `Example Mod 1.2`. Use the maintainer command below on the resulting file. Replace the path and key with your actual ones. The key is a stable identifier independent of the displayed name and version.

```powershell
python build-dependencies/prepare_pack.py "C:\MyStudio\resource_packs\castle-mod-example--digest.cctpack" example-mod
```

The command validates the page index and all page checksums, writes a separate file to the project’s local `resource_packs` folder and prints a filename and SHA-256 entry. Add that entry to [packs.json](build-dependencies/packs.json). For a replacement, use the same key and replace the old entry. Test the new set before publishing. Do not remove older packs that linked recordings still need without keeping a way to obtain those exact assets. A mod with custom gameplay rules can require additional analysis work even after its artwork is available.

## GitHub documentation

- [Clone to GitHub Desktop](https://docs.github.com/en/desktop/adding-and-cloning-repositories/cloning-a-repository-from-github-to-github-desktop)
- [Commit and push](https://docs.github.com/en/desktop/making-changes-in-a-branch/committing-and-reviewing-changes-to-your-project-in-github-desktop)
- [Manage releases](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)
- [Link to the latest release](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)
- [Latest release API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)
