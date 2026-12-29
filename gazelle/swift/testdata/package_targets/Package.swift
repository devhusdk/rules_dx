// swift-tools-version:5.9
import PackageDescription

/* .target(name: "Commented", path: "Loose") */
let core: Target.Dependency = .target(name: "Greeter")

let package = Package(
    name: "greeter",
    products: [.library(name: "Greeter", targets: ["Greeter"])],
    dependencies: [.package(path: "other")],
    targets: [
        .target(name: "Greeter", dependencies: [.target(name: "Shared", condition: .when(platforms: [.linux]))], exclude: ["Notes", "Text/Draft.swift"]),
        .target(name: "Shared", path: "Common/Code", sources: ["Kept", "One.swift"], swiftSettings: [.define("SHARED"), .enableUpcomingFeature("ExistentialAny"), .unsafeFlags(["-parse-as-library"])]),
        .executableTarget(name: "greet", dependencies: [core], path: "Examples/greet"),
        .target(name: "Legacy"),
        .target(name: "Computed", exclude: ignored),
        .testTarget(name: "ToolTests", dependencies: ["greet"]),
        .testTarget(name: "GreeterTests", dependencies: ["Greeter"], resources: [.copy("Fixtures")]),
    ]
)
