# Publishing Castle Telemetry

The updater uses the latest stable public release of [JunkSphere/castle-telemetry](https://github.com/JunkSphere/castle-telemetry). Players need the Windows ZIP. Studio also requires the matching JSON asset. The project uses the GitHub token provided for each workflow run. Keep personal credentials, game installations and real recordings outside the repository.

## 1. First release

The initial release supplies the resource packs that subsequent builds reuse. Use the existing verified pair of assets or [build them locally](BUILDING.md). Upload both files to the same release.

Open [Draft a new release](https://github.com/JunkSphere/castle-telemetry/releases/new).

1. Use **Choose a tag**. Enter `v0.7.1` and choose to create that tag on publication. Set **Target** to the tested `main` commit.
2. Set **Release title** to `Castle Telemetry 0.7.1`. Paste the contents of [RELEASE_NOTES.md](RELEASE_NOTES.md) into the description.
3. In the attachment area add **both** files from the same build. Wait for both uploads to finish. Keep the Windows ZIP intact. If you received a versioned release-assets ZIP, extract the outer archive once. Always keep the two filenames below unchanged. Do not open and re-save the JSON or recompress the ZIP.
4. Leave **Set as a pre-release** unticked. Select **Set as latest release**. Click **Publish release** once both assets appear. A draft cannot serve public update checks.

| Asset | Used by |
| --- | --- |
| `castle-telemetry-windows.zip` | Players and Studio. Includes the two plugin files, Studio, the regular and playback packs, the optional cc-plugins loader and notices. |
| `castle-telemetry-update.json` | Studio. Describes the contents, sizes, offsets and checksums of this exact ZIP. |

GitHub also provides its own source archives. Players should use the [Windows download](https://github.com/JunkSphere/castle-telemetry/releases/latest/download/castle-telemetry-windows.zip). Keep this link for future versions. Filenames inside the ZIP and the release tag carry the version.

## 2. Verify the first release

1. Open [the latest release](https://github.com/JunkSphere/castle-telemetry/releases/latest) signed out. Confirm both filenames and the tag. Open the Windows download from the README.
2. Extract that ZIP into a clean writable folder outside the game. Run `castle-telemetry-studio-v0.7.1.exe` and use **Check for updates**. With the game folder option off and all files intact, it should report that the installation is current.
3. For an end-to-end test, close Studio, move the **copy** of the Troll Mod pack in this test folder somewhere safe, then reopen Studio. Check again. The list should offer that pack. Approve the download, restart and check **Resource packs**. Leave the real game folder disconnected during this test.
4. To update game plugins, close Castle Crashers and wait for the artwork helper to finish. Select **Choose game plugins folder…** in the update window and point it at the actual `CastleCrashers\plugins`. It must contain exactly one matching versioned recorder DLL and artwork helper. Inspect the proposed paths. Windows may require a manual file copy if the folder is protected.

A GitHub 404 can mean the repository is private, the owner or repository differs, or no stable public release exists. For a digest or tag mismatch, check the exact uploaded assets. A changed archive requires a newly generated index. Studio refuses a downgrade and rejects missing SHA-256 digests. It trusts the publisher’s GitHub account and GitHub’s HTTPS release metadata. These hashes do not provide a separate publisher signature. Protect release access and review the files before publishing.

## 3. Build and review later releases

The **Windows release** workflow runs on changes to `castle-telemetry-studio/Cargo.toml` on `main`. You can also choose **Actions → Windows release → Run workflow** on `main`. It skips an existing release. It never replaces published assets or publishes a draft.

The build reads the version from Cargo, downloads the previous Windows ZIP and verifies every required pack against `build-dependencies/packs.json`. It runs the local test suite with synthetic data, builds the three Windows binaries, creates both release assets and checks that the updater can extract them. The build job can read the repository. A separate job has permission to create a draft release. Inspect the target commit, release notes and two files, test the build, then select **Set as latest release** and **Publish release**.

To add or replace packs, first attach a ZIP called `resource-packs.zip` to a separate prerelease with a tag such as `packs-0.7.2`. The ZIP should contain just the changed `.cctpack` files in its root or in `resource_packs/`. Commit the matching hashes to `build-dependencies/packs.json` and put the staging tag alone in `build-dependencies/pack-source.txt` with the version change. The workflow verifies all names and hashes and falls back to existing packs in the previous stable ZIP. Remove the staging tag file for the following release once the new packs are in the latest player ZIP. Keep any referenced staging release available for rebuilds.

## Changelogs for GitHub releases

Keep [CHANGELOG.md](CHANGELOG.md) in newest-first order, starting the archive at 0.7.7. Add a heading such as `## 0.7.8 (unreleased)` for work in progress. When publishing, remove the suffix, add the release date and tag link below the heading and retain all earlier entries. Update the index at the top. Keep version-specific changes in the changelog and installation guidance in [RELEASE_NOTES.md](RELEASE_NOTES.md).

The Windows release workflow puts the matching changes first and folds each previous version into its own expandable section. It leaves published releases untouched. To preview the complete GitHub description locally, run `python build-dependencies/release_notes.py 0.7.8` with the version being prepared. Check this text in the draft before publication.

## 4. Version and pack checklist

- Give each new public build a new stable version, including pack-only releases. Update the version in `castle-telemetry-studio/Cargo.toml` and its matching entry in `Cargo.lock`. Update the guides and release notes, then [build both projects](BUILDING.md) and run the packager. Keep the ZIP and JSON filenames unchanged. Create a tag with a lowercase `v` followed by the three numeric components.
- A custom mod pack stays local by default. To publish a new official mod, first use **Resource packs → Build resource pack from data folder…** and enter a display name ending in the version, such as `Example Mod 1.2`. Use the maintainer command below on the resulting file. Replace the path and key with your actual ones. The key is a stable identifier independent of the displayed name and version.

```powershell
python build-dependencies/prepare_pack.py "C:\MyStudio\resource_packs\castle-mod-example--digest.cctpack" example-mod
```

The command validates the page index and all page checksums, writes a separate file to the project’s local `resource_packs` folder and prints a filename and SHA-256 entry. Add that entry to [packs.json](build-dependencies/packs.json). For a replacement, use the same key and replace the old entry. Test the new set before publishing. Do not remove older packs that linked recordings still need without keeping a way to obtain those exact assets. A mod with custom gameplay rules can require additional analysis work even after its artwork is available.

For a manual release, attach the two new files from the same `releases/<version>` folder. Studio requests release metadata on a manual or opted-in startup check. It offers new and changed packs, and updates versioned programs after approval. The client will request just the necessary ZIP ranges when possible and can fall back to the full archive.

## GitHub documentation

- [Clone to GitHub Desktop](https://docs.github.com/en/desktop/adding-and-cloning-repositories/cloning-a-repository-from-github-to-github-desktop)
- [Commit and push](https://docs.github.com/en/desktop/making-changes-in-a-branch/committing-and-reviewing-changes-to-your-project-in-github-desktop)
- [Manage releases](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository)
- [Link to the latest release](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases)
- [Latest release API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)
