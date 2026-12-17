# Packaging

`scripts/package.sh` builds the packages of the OS it runs on into `.build/package/` (D82). The
`Package` workflow builds all three, installs each on a clean runner and opens the installed app.

| OS | Package | The app | The CLI (D55, D78) | The driver (D55) |
|---|---|---|---|---|
| macOS | `Crampet.app`, zipped | `Contents/MacOS/Crampet` | `Contents/Helpers/crampet` | `Contents/Resources/driver/` |
| Linux | `.deb`, AppImage | `usr/bin/crampet-app` | `usr/bin/crampet` | `usr/share/crampet/driver/` |
| Windows | MSI | `Crampet.exe` | `bin\crampet.exe`, on `PATH` | none: iOS needs a macOS host |

The licences of the bundled icons, font and simslim's service lists are in a `licenses` folder beside the driver (`licenses\` on Windows).
Packages are unsigned (ad hoc on macOS) until M13. The icons are placeholders.
