// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "getfactura",
    platforms: [.macOS(.v14)],
    dependencies: [.package(path: "../comun")],
    targets: [
        .target(name: "Ventana", dependencies: [.product(name: "Comun", package: "comun")]),
        .executableTarget(name: "getfactura", dependencies: ["Ventana"]),
        .testTarget(
            name: "VentanaTests",
            dependencies: ["Ventana", .product(name: "Apoyo", package: "comun")]),
    ]
)

// Para usar la app a distancia, mirando fotos: `mando.sh` lo pide. En la que se entrega no va, y
// `armar.sh` ni lo compila.
if Context.environment["GETFACTURA_ARMAR_MANDO"] != nil {
    package.targets.append(
        .executableTarget(
            name: "mando", dependencies: ["Ventana"], path: "Mando",
            swiftSettings: [.swiftLanguageMode(.v5)]))
}
