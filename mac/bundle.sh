#!/bin/sh
# Builds dist/WhatsUsingIt-mac.zip: one app for Apple silicon and Intel. Needs a Mac with Rust and Xcode's command line tools.
# SIGN_AS can name a Developer ID certificate. Without one the app runs, but macOS warns the first time.
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=14.2
cargo build --release --locked --target aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin

work=../build/mac
app="$work/What's using it.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$work/icon.iconset" ../dist
lipo -create -output "$app/Contents/MacOS/WhatsUsingIt" target/aarch64-apple-darwin/release/WhatsUsingIt target/x86_64-apple-darwin/release/WhatsUsingIt
for size in 16 32 128 256 512; do
  sips -z $size $size icon.png --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) icon.png --out "$work/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/icon.icns"
sed "s/{version}/$version/" Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
codesign --force --options runtime --sign "${SIGN_AS:--}" "$app"
codesign --verify --strict "$app"
rm -f ../dist/WhatsUsingIt-mac.zip
ditto -c -k --keepParent "$app" ../dist/WhatsUsingIt-mac.zip
echo "dist/WhatsUsingIt-mac.zip"
