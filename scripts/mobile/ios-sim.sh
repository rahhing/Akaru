target=aarch64-apple-ios-sim
profile="${AKARU_PROFILE:-release}"
output="$PWD/target/ios-app"
phone="$output/phone"
products="$phone/DerivedData/Build/Products"
bundle=app.akaru.mobile

export CARGO_TARGET_DIR="$output"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export IPHONEOS_DEPLOYMENT_TARGET=18.0

need() {
    local tool

    for tool in "$@"; do
        command -v "$tool" >/dev/null || { echo "$tool is needed." >&2; exit 1; }
    done
}

pick_device() {
    xcrun simctl list devices available | awk -v kind="$1" -v state="$2" -F '[()]' \
        '$0 ~ kind && $0 ~ state && !found { print $(NF-3); found = 1 }'
}

choose_device() {
    local pattern

    case "${AKARU_DEVICE:-iphone}" in
        iphone) pattern="iPhone" ;;
        ipad) pattern="iPad" ;;
        *) echo "AKARU_DEVICE must be iphone or ipad." >&2; exit 1 ;;
    esac

    device="${AKARU_SIMULATOR:-$(pick_device "$pattern" Booted)}"
    device="${device:-$(pick_device "$pattern" Shutdown)}"
    [[ -n "$device" ]] || { echo "No $pattern simulator. Create one in Xcode." >&2; exit 1; }
}

draw_icon() {
    local icons="$phone/Assets.xcassets/AppIcon.appiconset"

    mkdir -p -- "$icons"
    if command -v rsvg-convert >/dev/null; then
        rsvg-convert -b '#000000' -w 1024 -h 1024 -o "$icons/akaru.png" assets/akaru.svg
    else
        need magick
        magick -background '#000000' -density 300 assets/akaru.svg -resize 1024x1024 \
            -alpha remove "$icons/akaru.png"
    fi
    cat > "$icons/Contents.json" <<'JSON'
{
  "images": [
    { "filename": "akaru.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" }
  ],
  "info": { "author": "xcode", "version": 1 }
}
JSON
}

build_library() {
    mkdir -p -- "$phone"
    cargo rustc --locked -p akaru-slint --lib --crate-type staticlib --profile "$profile" \
        --features "${AKARU_FEATURES:-}" --target "$target" \
        -- --print "native-static-libs=$phone/libraries"
    printf 'OTHER_LDFLAGS = $(inherited) -L%s -lakaru_slint %s\n' \
        "$output/$target/${profile/#dev/debug}" \
        "$(tr '\n' ' ' < "$phone/libraries")" > "$phone/Rust.xcconfig"
}

build_app() {
    need cargo xcodegen xcodebuild
    build_library
    draw_icon
    xcodegen generate --spec apple/Phone/project.yml --quiet
    xcodebuild -project apple/Phone/AkaruPhone.xcodeproj -scheme AkaruPhone \
        -configuration Debug -destination "platform=iOS Simulator,id=$device" \
        -derivedDataPath "$phone/DerivedData" -quiet "$1"
}

start_device() {
    xcrun simctl boot "$device" 2>/dev/null || true
    xcrun simctl bootstatus "$device" -b >/dev/null
}
