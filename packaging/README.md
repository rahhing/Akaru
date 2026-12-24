# Package the Akaru desktop app

Build on the deployment architecture with the Rust toolchain for that OS. Supply libmpv and
its matching runtime libraries from a trusted source. Record the exact build and checksum,
and retain its license notices and corresponding source when redistributing it.

The packaging scripts include the notices for the assets tracked in Akaru.
Those notices do not cover the separately supplied libmpv binary or other
runtime libraries; record and include their notices for each distributable.

## Windows portable zip

Use the x64 mpv-dev archive from shinchiro or zhongfly and extract it to a directory
containing `libmpv-2.dll`. The packaging script reads the DLL exports to make the import
library and zips the release executable and the web video helper `akaru-ytdlp.exe` with the
DLLs from that directory. Include any non-system DLLs the chosen mpv build needs.

```sh
rustup target add x86_64-pc-windows-gnu
packaging/windows/build-portable.sh /path/to/mpv-dev /path/to/output
```

This needs Bash, zip, LLVM's `llvm-readobj` and `llvm-dlltool`, and the GNU Windows linker.
For MSVC, add `x86_64-pc-windows-msvc` and pass it as the third argument. Run from an environment
with the MSVC linker and `lib.exe`. The script can also use an existing `mpv.lib`. A development
build can use an existing import library directory through `AKARU_MPV_LIB_DIR`. The executable
imports `libmpv-2.dll` by name and Windows loads the copy beside it.

Extract the zip and run `akaru-slint.exe` from the extracted directory. Run the included
`Register-Url.ps1` from PowerShell to associate `akaru://` links for your Windows account.
Run it again after relocating the extracted folder.

## macOS app bundle

Install Xcode command line tools, Python 3, librsvg (or ImageMagick), and a native build of libmpv.
The default libmpv location comes from Homebrew. For a development build, set
`AKARU_MPV_LIB_DIR="$(brew --prefix mpv)/lib"` before Cargo.

```sh
brew install mpv librsvg
packaging/macos/build-app.sh /path/to/output
```

The optional second argument is a directory containing `libmpv.dylib`. The script creates
`akaru.app` with its Info.plist, the web video helper beside the executable, an ICNS icon
rendered from `assets/akaru-macos.svg`, which follows the macOS icon grid, and a
`Contents/Frameworks` directory. It resolves linked non-system dylibs recursively and
rewrites their load paths to the copies within the bundle. Launch Services reads the
`akaru://` association after the app is installed or launched.

The local bundle is signed with your Apple Development certificate when one is in the
keychain, so the signature stays the same across rebuilds and macOS remembers keychain
access. Without one it is ad hoc signed, and `AKARU_CODESIGN_IDENTITY=-` forces that. For
distribution, set
`AKARU_CODESIGN_IDENTITY` to a Developer ID Application identity when building. The script
signs the dylibs and the helper first and signs the app with hardened runtime. Archive with
`ditto -c -k --keepParent akaru.app Akaru.zip`, submit the zip using
`xcrun notarytool submit Akaru.zip --keychain-profile <profile> --wait`, staple with
`xcrun stapler staple akaru.app`, then recreate the distribution zip.

## Arch Linux (Pacman)

Build the native Rust desktop package from the checked-out Git commit. The builder
creates a checksummed source snapshot and keeps the ELF executable, icons, and
desktop file under Pacman ownership. The installed source revision is recorded in
`/usr/share/doc/akaru/SOURCE_REVISION`. It does not install dependencies or the
resulting package unless you explicitly pass the corresponding makepkg flags.

```sh
packaging/linux/build-arch.sh /path/to/empty-package-work --syncdeps
packaging/linux/check-arch-package.sh /path/to/empty-package-work/akaru-*.pkg.tar.zst \
  "$(cat /path/to/empty-package-work/AKARU_SOURCE_REVISION)"
sudo pacman -U /path/to/empty-package-work/akaru-*.pkg.tar.zst
```

The recipe builds the web video helper separately and installs it at
`/usr/lib/akaru/akaru-ytdlp`. Deno 2.3 or later enables the full set of YouTube
qualities. Node 22 or later also works. FFmpeg joins separate audio and video.

The verifier uses `bsdtar`, `readelf`, and `desktop-file-validate` to check a
locally built package's source revision, core file layout, and architecture,
then prints its sizes and checksum without executing it or modifying the
system. It is not a signature, runtime, or installation check.

The regular build runs headless desktop tests. Use `--nocheck` only if you already
verified the same source revision separately. To avoid two competing launchers,
remove or move aside the old user-local launcher's files only after verifying the
package. User profiles and downloaded media are not package-owned files.

## Linux AppImage and Flatpak

The local Linux installer strips link symbols from the installed executable
without modifying Cargo's build output. Set `AKARU_KEEP_SYMBOLS=1` when you need
local symbols in that installed copy. Release package measurements should be
reported separately from Cargo's build cache.

For an AppImage, build on the oldest distribution you intend to support and install its
libmpv development package. Supply `linuxdeploy`, `appimagetool`, and `readelf` for the
same architecture. Set `AKARU_GLIBC_MAX` to the glibc version of that baseline.
The builder rejects the executable and bundled ELF libraries if they require newer
glibc symbols. Still run the packaged app on the baseline before publishing.

```sh
cargo build --locked -p akaru-slint --release
cargo build --locked -p akaru-ytdlp --release
AKARU_GLIBC_MAX=2.35 packaging/linux/build-appimage.sh target/release/akaru-slint /path/to/output
```

Both builders expect `akaru-ytdlp` beside the supplied `akaru-slint` executable.

For Flatpak, use the matching `org.freedesktop.Sdk` and `org.freedesktop.Platform` on your
architecture. Build Akaru and libmpv against that SDK and stage libmpv with its
remaining non-platform runtime dependencies in a library directory. The script places
them in `/app/lib` and exports an installable Flatpak bundle. The default runtime is
`25.08`. Set `AKARU_FLATPAK_RUNTIME` when building against a different installed branch.

```sh
packaging/linux/build-flatpak.sh /path/to/akaru-slint /path/to/runtime-libs /path/to/output
flatpak install --user /path/to/output/Akaru.flatpak
```

Flatpak exports the `akaru://` desktop entry. An AppImage needs desktop integration or a
user-installed desktop entry with `Exec` pointing to the AppImage and retaining `%u`.
