// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "Bingo",
    platforms: [.iOS(.v17)],
    dependencies: [.package(url: "https://github.com/googlecast/google-cast-ios-sdk", exact: "4.8.6")],
    targets: [
        .executableTarget(
            name: "Bingo",
            dependencies: [.product(name: "GoogleCastStatic", package: "google-cast-ios-sdk")],
            path: "Sources",
            // Sem isto a biblioteca do Cast fecha o app ao abrir.
            linkerSettings: [.unsafeFlags(["-Xlinker", "-ObjC"])]
        )
    ]
)
