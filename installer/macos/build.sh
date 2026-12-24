#!/bin/bash
# Builds SauravScope.app for Apple and Intel Macs, then a disk image and a
# portable zip into dist/.
# Needs a Mac with Rust, Python 3 and Xcode's command line tools.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
# Keep this computer's folder and user names out of the published app.
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo${sep}--remap-path-prefix=$PWD=src"

targets=(aarch64-apple-darwin x86_64-apple-darwin)
rustup target add "${targets[@]}"
for t in "${targets[@]}"; do
  cargo build --release --locked --bin sauravscope --target "$t"
done

work=target/macos
app="$work/image/SauravScope.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/SauravScope.iconset" dist
lipo -create -output "$app/Contents/MacOS/SauravScope" \
  target/aarch64-apple-darwin/release/sauravscope target/x86_64-apple-darwin/release/sauravscope
sed "s/@VERSION@/$version/" installer/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon-mac.png --out "$work/SauravScope.iconset/icon_${s}x$s.png" > /dev/null
  sips -z $((s * 2)) $((s * 2)) assets/icon-mac.png --out "$work/SauravScope.iconset/icon_${s}x$s@2x.png" > /dev/null
done
iconutil -c icns -o "$app/Contents/Resources/SauravScope.icns" "$work/SauravScope.iconset"
python3 installer/licenses.py aarch64-apple-darwin "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"

# "-" signs without an identity: enough to run, but macOS will still ask first.
codesign --force --sign "${SIGN_IDENTITY:--}" --options runtime "$app"
codesign --verify --strict --verbose=2 "$app"

ln -s /Applications "$work/image/Applications"
dmg="dist/SauravScope-$version-macos.dmg"
hdiutil create -volname SauravScope -srcfolder "$work/image" -fs HFS+ -format UDZO -ov "$dmg"
hdiutil verify "$dmg"
zip="dist/SauravScope-$version-macos-portable.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
(cd dist && shasum -a 256 "$(basename "$dmg")" "$(basename "$zip")" > SHA256SUMS-macos.txt && cat SHA256SUMS-macos.txt)
