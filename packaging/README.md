# Package the Akaru desktop app

Build on the deployment architecture with the Rust toolchain for that OS. Supply libmpv and
its matching runtime libraries from a trusted source. Record the exact build and checksum,
and retain its license notices and corresponding source when redistributing it.

## Windows portable zip

Use the x64 mpv-dev archive from shinchiro or zhongfly and extract it to a directory
containing `libmpv-2.dll`. The packaging script reads the DLL exports to make the import
library and zips the release executable with the DLLs from that directory. Include any
non-system DLLs the chosen mpv build needs.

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
`Akaru.app` with its Info.plist, an ICNS icon rendered from `assets/akaru-macos.svg`, which follows the macOS icon grid, and a
`Contents/Frameworks` directory. It resolves linked non-system dylibs recursively and
rewrites their load paths to the copies within the bundle. Launch Services reads the
`akaru://` association after the app is installed or launched.

The local bundle is signed with your Apple Development certificate when one is in the
keychain, so the signature stays the same across rebuilds and macOS remembers keychain
access. Without one it is ad hoc signed, and `AKARU_CODESIGN_IDENTITY=-` forces that. For
distribution, set
`AKARU_CODESIGN_IDENTITY` to a Developer ID Application identity when building. The script
signs the dylibs first and signs the app with hardened runtime. Archive with
`ditto -c -k --keepParent Akaru.app Akaru.zip`, submit the zip using
`xcrun notarytool submit Akaru.zip --keychain-profile <profile> --wait`, staple with
`xcrun stapler staple Akaru.app`, then recreate the distribution zip.

## Linux AppImage and Flatpak

For an AppImage, build on the oldest distribution you intend to support and install its
libmpv development package. Supply `linuxdeploy` and `appimagetool` for the same architecture.
The script deploys the executable and its libraries, preserving the desktop entry and icon.

```sh
cargo build --locked -p akaru-slint --release
packaging/linux/build-appimage.sh target/release/akaru-slint /path/to/output
```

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
