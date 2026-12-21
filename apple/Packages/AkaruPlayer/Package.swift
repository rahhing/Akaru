// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "AkaruPlayer",
    platforms: [
        .iOS(.v18),
        .macOS(.v15),
    ],
    products: [
        .library(
            name: "AkaruPlayer",
            targets: ["AkaruPlayer"]
        ),
    ],
    dependencies: [
        .package(url: "https://github.com/mpvkit/MPVKit.git", from: "1.1.1"),
        .package(path: "../AkaruUI"),
    ],
    targets: [
        .target(
            name: "AkaruPlayer",
            dependencies: [
                .product(name: "MPVKit", package: "MPVKit"),
                .product(name: "AkaruUI", package: "AkaruUI"),
            ]
        ),
        .testTarget(
            name: "AkaruPlayerTests",
            dependencies: ["AkaruPlayer"]
        ),
    ]
)
