#!/bin/sh
# Build the nex Android APK: `cargo apk build`, then add the app's activity class
# (java/NexActivity.java, compiled to classes.dex), zipalign and sign again with the same key
# cargo-apk used. cargo-apk can't put Java into an APK itself. See README.md.
#
# Usage: nex-android/build-apk.sh [--release] [--install]
#   --release  a release build, signed with $CARGO_APK_RELEASE_KEYSTORE
#              ($CARGO_APK_RELEASE_KEYSTORE_PASSWORD); else a debug build with the debug key
#   --install  then install it on the phone plugged in (adb install -r)
# Needs ANDROID_HOME (the SDK, with build-tools and a platform), ANDROID_NDK_ROOT, javac and zip.
set -eu

profile=debug
install=
for arg in "$@"; do
    case $arg in
        --release) profile=release ;;
        --install) install=1 ;;
        *)
            echo "usage: $0 [--release] [--install]" >&2
            exit 2
            ;;
    esac
done

: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
root=$(cd "$(dirname "$0")/.." && pwd)
build_tools=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -n 1)
android_jar=$(find "$ANDROID_HOME/platforms" -mindepth 1 -maxdepth 1 | sort -V | tail -n 1)/android.jar
[ -x "$build_tools/d8" ] || { echo "no build-tools in $ANDROID_HOME" >&2; exit 1; }
[ -f "$android_jar" ] || { echo "no platform in $ANDROID_HOME" >&2; exit 1; }

cd "$root"
if [ "$profile" = release ]; then
    NEX_APK_BUILD=1 cargo apk build -p nex-android --release
    keystore=${CARGO_APK_RELEASE_KEYSTORE:?set CARGO_APK_RELEASE_KEYSTORE to the release key}
    NEX_KEYSTORE_PASSWORD=${CARGO_APK_RELEASE_KEYSTORE_PASSWORD:?set CARGO_APK_RELEASE_KEYSTORE_PASSWORD}
else
    NEX_APK_BUILD=1 cargo apk build -p nex-android
    # cargo-apk's own fallbacks for a debug build.
    keystore=${CARGO_APK_DEV_KEYSTORE:-$HOME/.android/debug.keystore}
    NEX_KEYSTORE_PASSWORD=${CARGO_APK_DEV_KEYSTORE_PASSWORD:-android}
fi
export NEX_KEYSTORE_PASSWORD
apk=$root/target/$profile/apk/nex.apk

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/classes"
javac -source 8 -target 8 -Xlint:-options -encoding UTF-8 -bootclasspath "$android_jar" \
    -d "$work/classes" nex-android/java/NexActivity.java
find "$work/classes" -name '*.class' -exec "$build_tools/d8" --min-api 26 --release \
    --lib "$android_jar" --output "$work" {} +
(cd "$work" && zip -q "$apk" classes.dex)
"$build_tools/zipalign" -p -f 4 "$apk" "$work/aligned.apk"
"$build_tools/apksigner" sign --ks "$keystore" --ks-pass env:NEX_KEYSTORE_PASSWORD --out "$apk" "$work/aligned.apk"
"$build_tools/apksigner" verify "$apk"
unzip -l "$apk" | grep -q ' classes.dex$' || { echo "classes.dex is missing from $apk" >&2; exit 1; }
echo "Built $apk"

if [ -n "$install" ]; then
    adb install -r "$apk"
fi
