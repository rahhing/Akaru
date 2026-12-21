// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "AkaruKit",
    platforms: [.iOS(.v18)],
    products: [.library(name: "AkaruKit", targets: ["AkaruKit"])],
    targets: [
        .binaryTarget(name: "akaru_ffiFFI", path: "AkaruKit.xcframework"),
        .target(
            name: "AkaruKit",
            dependencies: ["akaru_ffiFFI"],
            linkerSettings: [
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedLibrary("c++"),
                .linkedLibrary("z")
            ]
        )
    ]
)
