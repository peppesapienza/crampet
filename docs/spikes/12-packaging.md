# Spike #269 — Packaging the app on macOS, Linux and Windows

Date: 2026-12-05 · macOS 27.0.1, Xcode 27.2 · Rust 1.100.1 · Docker `rust:1.100` (Debian, aarch64) ·
cargo-packager 0.11.8, cargo-bundle 0.12.0 · GPUI from Zed at `1a851b9f` ([10-gpui](10-gpui.md)).
Code in `spikes/rust/gpui/`: the app is `src/bin/crampet-app.rs`, a GPUI window that prints where it found the CLI
and the driver's products (`--smoke` quits after the window opens), and `src/bin/crampet.rs` stands in for the CLI.
The placeholder icon is `packaging/icons/` (`make_icon`): `apps/macos`'s AppIcon set has no images.

| Command (from `spikes/rust/gpui` unless noted) | Output in `target/package/` |
|---|---|
| `packaging/macos/build-app.sh` (`UNIVERSAL=1`, `SIGN_IDENTITY=…`) | `macos/Crampet.app`, `macos/Crampet.zip` |
| `cargo packager --release -f app,dmg` (tools installed with `cargo install --locked cargo-packager@0.11.8`) | `packager/` |
| `cargo bundle --release --bin crampet-app` (cargo-bundle 0.12.0) | `../release/bundle/` |
| from the repo root: `spikes/rust/gpui/packaging/linux/build.sh` | `linux/*.deb`, `linux/*.AppImage` |

The screen was locked throughout (as in [10](10-gpui.md)), so "launches" means the process started, GPUI opened
its window and the app quit cleanly, not that anyone saw it.

## macOS

### The bundle
`build-app.sh` is a plain script, about 60 lines: `cargo build`, the folders D55 asks for, an `Info.plist` from a
template, an `.icns` from `sips` and `iconutil`, then `codesign` inside out with the hardened runtime and an empty
entitlements file (no sandbox, ADR-0006):

```
Crampet.app/Contents/
  Info.plist              app.peppe.Crampet (today's bundle id), developer-tools category, LSMinimumSystemVersion 11.0
  MacOS/Crampet           the app
  Helpers/crampet         the CLI (D55: MacOS/crampet would collide with MacOS/Crampet on a case-insensitive volume)
  Resources/AppIcon.icns
  Resources/driver/       CrampetDriver's built products (D55), filled by the release pipeline
```

- **Signed ad hoc with the hardened runtime** (`flags=0x10002(adhoc,runtime)`); `codesign --verify --strict --deep`
  passes. It launches from the terminal and through LaunchServices (`open -n -W … --args --smoke`), and finds its
  helper and driver folder. GPUI needs no runtime exception: with `runtime_shaders` it compiles its Metal shaders
  at launch under the hardened runtime without complaint.
- **Gatekeeper rejects it** (`spctl --assess`: rejected), as it does any ad hoc signature. That's what notarisation
  fixes.
- **Launch time**: ~0.29 s from exec to the window opening and quitting (`--smoke` minus its 1 s timer, 5 runs),
  shaders included.
- **Size**, stripped (the script turns debug info off): the bundle is 8.3 MB (the app 8.2 MB, the CLI stub
  0.36 MB), the zip for notarisation and download 3.6 MB. With the spike's line-table debug info the app was
  11.9 MB.
- **Build time**: a cold release build for an explicit `--target` (its own target dir) took 4 min 14 s on a loaded
  Mac (load average ~100); a rebuild after changing the profile took 63 s for the whole script; packaging itself
  is under 5 s.
- **The minimum macOS** is whatever `MACOSX_DEPLOYMENT_TARGET` the binary was built with (Rust's default on Apple
  silicon is 11.0; `otool` shows `minos 11.0`). The Swift app requires macOS 27.0 today; the Rust app can go lower if
  wanted. That's an owner call, not this spike's: the script takes `MIN_MACOS`.
- `UNIVERSAL=1` builds `x86_64-apple-darwin` too and joins them with `lipo` (not run here: it needs
  `rustup target add x86_64-apple-darwin` and another cold build).

### The tools, compared

| | Plain script | cargo-packager 0.11.8 | cargo-bundle 0.12.0 |
|---|---|---|---|
| CLI in `Contents/Helpers/` (D55) | yes | **no**: every binary goes in `Contents/MacOS/` | **no**: one binary per bundle |
| Executable name | `Crampet` | the bin's name (`crampet-app`); naming the bin `Crampet` would collide with `crampet` | the bin's name |
| Resources at `Resources/driver/` | yes | yes (mapped) | **no**: keeps the source path (`Resources/packaging/…`) |
| Hardened runtime, entitlements, ad hoc sign | yes | yes | no: only with a `.p12`, else just the linker's signature (unsealed bundle) |
| Info.plist | ours, as a template | generated (adds the legacy `LSRequiresCarbon`), or a file to merge | generated (adds `LSRequiresCarbon`) |
| DMG | `hdiutil` if wanted | **fails without Finder**: its create-dmg step scripts Finder over AppleEvents, which timed out here (locked screen; a CI runner has the same problem) | worked (`hdiutil` only), 3.8 MB |
| Notarisation | `notarytool` + `stapler`, two commands | built in (Apple ID or App Store Connect key) | no |
| Also does | — | `.deb`, AppImage, pacman, WiX MSI, NSIS | `.deb`, `.rpm`, AppImage, WiX MSI (older) |

The plain script is the only one that gives D55's layout without patching. On macOS, the bundle is just a folder,
and the script makes it explicit and easy to review.

### Notarisation (not done: no credentials)
What a notarised `Crampet.app` needs, on top of what the script does:
- A **Developer ID Application** certificate (a paid Apple Developer Program membership) in the keychain or a
  `.p12` in CI, passed as `SIGN_IDENTITY`. The script then signs with `--timestamp` (a secure timestamp is required)
  and `--options runtime` (already there). No `get-task-allow` entitlement (we add none).
- Every Mach-O inside is signed with that identity, inside out (the helper, then the bundle; CrampetDriver's
  prebuilt products under `Resources/driver/` too, which is new work: today they're built for the simulator and
  never notarised).
- `xcrun notarytool submit Crampet.zip --wait` with an App Store Connect API key (`--key`, `--key-id`,
  `--issuer`: the CI-friendly option) or an Apple ID with an app-specific password, then
  `xcrun stapler staple Crampet.app` so it opens offline, and zip it again for the release.
- A DMG, if we ship one, is signed and notarised the same way. Homebrew's cask (ADR-0006) can take the zip.

### The Metal Toolchain and CI
GPUI precompiles its Metal shaders at build time with Xcode's `metal` compiler, and Xcode 27 ships it as a separate
component (`xcodebuild -showComponent MetalToolchain`: `uninstalled` here). Two ways through:
- **Keep `runtime_shaders`** (what the spike does): no build-time dependency, shaders compile at launch, which cost
  nothing visible here (~0.29 s to an open window, everything included). Metal caches compiled shaders per user.
- **Install the component in the release job** (`xcodebuild -downloadComponent MetalToolchain`, ~700 MB): the
  precompiled path Zed ships. It has to be in every macOS job that builds the app, CI's `macos-latest` included;
  whether GitHub's runner image already carries it wasn't checked from here.
The `cargo test` jobs (rust.yml) don't build the app yet, so they aren't affected until M7.

## Linux
`packaging/linux/build.sh` builds in `rust:1.100` with cargo-packager, then installs the `.deb` into a clean
`debian:trixie-slim` and runs `crampet-app --smoke` and the AppImage there (no display server: GPUI starts
headless and the window opens there; a desktop session is still to try).

| Package | Size | Built in | Installs and launches on a clean Debian |
|---|---|---|---|
| `.deb` (arm64) | 10.4 MB | 163 s build (after a profile change; a cold one was 6 min in [10](10-gpui.md)) + 6 s packaging | yes: `/usr/bin/crampet-app`, `/usr/bin/crampet`, a `.desktop` file, depends on the X11, Wayland, Vulkan and font libraries |
| AppImage (aarch64) | 10.7 MB | (same run) | yes, with `APPIMAGE_EXTRACT_AND_RUN=1` (Docker has no FUSE) |

- **Strip the binaries.** With the spike's `debug = "line-tables-only"` the Linux app is 240 MB (macOS keeps debug
  info out of the binary, so it's 12 MB there); stripped it's 26 MB. The scripts set `CARGO_PROFILE_RELEASE_STRIP`;
  the app's release profile should do the same and keep symbols aside for crash reports.
- **What GPUI needs at runtime.** `ldd` lists only libc, X11's `xcb`/`xkbcommon` (+`-x11`), FreeType, libpng, zlib,
  bzip2 and brotli. **Wayland, Vulkan and fontconfig are loaded with `dlopen`**, so `ldd` doesn't show them and the
  AppImage didn't bundle them: the host needs `libwayland-client0` (Wayland) or the X11 libraries, `libvulkan1` and
  a Vulkan driver (GPUI's Linux renderer is wgpu, through `gpui_wgpu`, on Vulkan: Mesa on most desktops; its GLES backend is compiled in too), and fontconfig with at least
  one font. The `.deb` declares them (`[package.metadata.packager.deb] depends`); the AppImage relies on the host.
- **Two mismatches with D55**: cargo-packager puts resources in `/usr/lib/crampet-app/` (D55 expects
  `<prefix>/share/crampet/driver`), and names the package after the product (`crampet`) but the files after the bin
  (`crampet-app_0.0.0_arm64.deb`). Both are config or a post-step, not blockers.
- Not checked: x86_64 packages (this Mac builds aarch64 in Docker; CI's ubuntu runners are x86_64), signing (`.deb`
  repos sign the repository, not the package; AppImages can carry a GPG signature), and a desktop session on Wayland
  and on X11.

## Windows (no machine here)
- **Compiles**: `cargo check --target x86_64-pc-windows-msvc --bin crampet-app --bin crampet` passes, with the
  `llvm-rc` stub from [10](10-gpui.md) (check doesn't link).
- **An MSI needs a Windows host.** cargo-packager's `wix` format downloads WiX 3.11's binaries (`candle`, `light`)
  and runs them; they're Windows executables. Its NSIS format can run `makensis` on Linux or macOS, but it needs a
  Windows `.exe` to wrap, and a release `.exe` needs `fxc.exe` for GPUI's shaders ([10](10-gpui.md)) and the MSVC
  linker: both Windows-only (cross-linking with `cargo-xwin` would bring in the MSVC SDK and its licence). So both
  installers are a `windows-latest` CI job.
- **Signing**: the `.exe`s and the `.msi` are signed with `signtool` (or cargo-packager's `sign_command` hook,
  which takes any signer). A certificate is needed: an OV/EV code-signing certificate on a hardware token or in a
  cloud HSM, or Microsoft's hosted signing service. Without one, SmartScreen warns on every download. Which to buy
  is an owner call.
- **Layout (D55 on Windows)**: NTFS is case-insensitive, like APFS, so `Crampet.exe` and `crampet.exe` can't
  share a folder. The CLI goes in a subfolder (`bin\crampet.exe`, which the installer adds to `PATH`), or the app
  takes another name.

## Recommendation
**M7 (the app ships for testing):**
1. **macOS: the plain script**, grown from `build-app.sh`: it's the only tool that gives D55's layout, it signs with
   the hardened runtime, and notarisation is two more commands. Keep `runtime_shaders` until the release job
   installs the Metal Toolchain, then decide on measured launch times.
2. **Linux: cargo-packager** for the `.deb` and the AppImage. Fix the resource path to `share/crampet/driver` and
   the package file name in its config; build x86_64 on CI's ubuntu runner.
3. **Windows: cargo-packager's WiX MSI** on a `windows-latest` job (R-O10's working assumption), unsigned until a
   certificate exists; or NSIS if WiX 3's age is a problem.
4. Strip release binaries everywhere; keep the debug info as a separate artifact.

**M13 (signed releases):** a release workflow on three runners: a Developer ID certificate and an App Store Connect
API key for macOS (sign, notarise, staple, Homebrew cask), a code-signing certificate for Windows (`signtool` over
the `.exe`s and the `.msi`), and a signed apt repository or a signed AppImage for Linux. CrampetDriver's products
inside the Mac bundle have to be signed and notarised with it.

## Owner decisions
- **The app's executable name** on Windows (and the CLI's place on each OS): NTFS and APFS are both case-insensitive,
  so `Crampet` and `crampet` can't share a folder. D55 answered it for macOS (`Helpers/`); Windows and Linux need
  their answer.
- The Mac app's minimum macOS (27.0 today; the Rust build can target 11.0).
- Certificates: Developer ID (Apple) and a Windows code-signing certificate, and who holds them.
- R-O10 (MSI on Windows, AppImage and `.deb` on Linux) stands as the working assumption; nothing here argues
  against it.

## Left
- Notarise with real credentials, and launch the notarised download on a clean Mac (quarantine attribute set).
- Run the `.deb` and the AppImage in a Wayland and an X11 session, on x86_64.
- Build, sign and install the MSI on Windows 11, and launch it.
- Put CrampetDriver's prebuilt products into `Resources/driver/` and check that the CLI inside the bundle finds and
  runs them.
