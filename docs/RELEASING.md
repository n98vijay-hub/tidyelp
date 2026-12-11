# Releasing Tidyelp

1. Set the same version (for example `0.2.0`) in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`, and merge that to `main`.
2. Start the build, one of two ways:
   - On GitHub, open Actions, pick **Release**, click **Run workflow** on `main`. It uses the version in `tauri.conf.json` and makes the tag `v0.2.0` when the draft is published.
   - Or push a tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. The **Release** workflow checks that the tag matches all three versions, runs the tests, and builds installers:
   - Windows: `.msi` and `.exe` (NSIS)
   - Mac: `.dmg` for Apple silicon and for Intel
   - Linux: `.AppImage`, `.deb` and `.rpm`
4. The installers are attached to a **draft** GitHub release marked pre-release. Nothing is public until someone opens the draft, checks it and clicks Publish.

## Signing

Without signing, the installers work but Mac and Windows show a security warning. Mac builds are always ad-hoc signed (`signingIdentity: "-"`), because a completely unsigned Apple-silicon app is reported as "damaged" with no way to open it; the workflow checks this with `codesign --verify`.

**Mac** (Apple Developer Program, $99 a year). Add these repository secrets under Settings, Secrets and variables, Actions:

| Secret | What it is |
| --- | --- |
| `APPLE_CERTIFICATE` | The "Developer ID Application" certificate exported as .p12, then base64 encoded |
| `APPLE_CERTIFICATE_PASSWORD` | The password chosen when exporting the .p12 |
| `APPLE_SIGNING_IDENTITY` | For example `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | The Apple ID email of the developer account |
| `APPLE_PASSWORD` | An app-specific password from appleid.apple.com, not the account password |
| `APPLE_TEAM_ID` | The 10-character team ID |

The workflow signs and notarizes only when all six exist.

**Windows** (Azure Trusted Signing). This step will be added to the workflow once the account exists.

## Testing the workflow

A pull request that changes `.github/workflows/release.yml` runs the same build without creating a release. The installers are kept for 7 days as downloadable artifacts on that run's page.
