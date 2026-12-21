// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "AkaruUI",
    platforms: [
        .iOS(.v18),
        .macOS(.v15),
        .tvOS(.v18),
    ],
    products: [
        .library(
            name: "AkaruUI",
            targets: ["AkaruUI"]
        ),
    ],
    targets: [
        .target(
            name: "AkaruUI",
            resources: [
                .process("Resources"),
            ]
        ),
    ]
)
