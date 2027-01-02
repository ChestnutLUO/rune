#!/bin/sh

# Builds the library that tells Rune what other apps play, and puts it into the app. A build phase
# of the Runner target runs this.

set -e

target="$TARGET_BUILD_DIR/$FRAMEWORKS_FOLDER_PATH/libRuneNowPlaying.dylib"

# It uses a private framework, which the App Store does not accept. Without the library, Rune
# does not offer to follow other apps.
case "$PRODUCT_BUNDLE_IDENTIFIER" in
*.appstore)
  rm -f "$target"
  exit 0
  ;;
esac

set --
for arch in $ARCHS; do
  set -- "$@" -arch "$arch"
done

mkdir -p "$(dirname "$target")"
xcrun --sdk macosx clang "$@" \
  "-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET" \
  -dynamiclib -fobjc-arc -fvisibility=hidden -O2 -Wall \
  -install_name "@rpath/libRuneNowPlaying.dylib" \
  -framework AppKit -framework CoreGraphics -framework Foundation -framework ImageIO \
  -o "$target" "$SRCROOT/NowPlayingReader/RuneNowPlaying.m"

if [ "$CODE_SIGNING_ALLOWED" != "NO" ] && [ -n "$EXPANDED_CODE_SIGN_IDENTITY" ]; then
  /usr/bin/codesign --force --sign "$EXPANDED_CODE_SIGN_IDENTITY" --timestamp=none "$target"
fi
