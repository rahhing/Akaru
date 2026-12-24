profile="${AKARU_PROFILE:-release}"
features="${AKARU_FEATURES:-}"
output="$PWD/target/ios-app"
phone="$output/phone"
products="$phone/DerivedData/Build/Products"
bundle="${AKARU_BUNDLE:-app.akaru.mobile}"

export CARGO_TARGET_DIR="$output"
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export IPHONEOS_DEPLOYMENT_TARGET=18.0

need() {
    local tool

    for tool in "$@"; do
        command -v "$tool" >/dev/null || { echo "$tool is needed." >&2; exit 1; }
    done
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
        --features "$features" --target "$target" \
        -- --print "native-static-libs=$phone/libraries"
    printf 'AKARU_BUNDLE = %s\nOTHER_LDFLAGS = $(inherited) -L%s -lakaru_slint %s\n' \
        "$bundle" "$output/$target/${profile/#dev/debug}" \
        "$(tr '\n' ' ' < "$phone/libraries")" > "$phone/Rust.xcconfig"
}

build_app() {
    need cargo xcodegen xcodebuild
    build_library
    draw_icon
    xcodegen generate --spec apple/Phone/project.yml --quiet
    xcodebuild -project apple/Phone/AkaruPhone.xcodeproj -scheme AkaruPhone \
        -configuration Debug -destination "$destination" \
        -derivedDataPath "$phone/DerivedData" -quiet "$@"
}
