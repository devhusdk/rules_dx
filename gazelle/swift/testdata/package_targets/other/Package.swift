// swift-tools-version:5.9
import PackageDescription

let package = Package(name: "other", targets: ["Alpha", "Beta"].map { .target(name: $0) } + [.testTarget(name: "OnlyTests")])
