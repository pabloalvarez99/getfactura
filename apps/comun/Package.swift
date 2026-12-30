// swift-tools-version: 6.0
import PackageDescription

// Lo que no es ventana, igual en Mac y en iPhone.
// La biblioteca de Rust la arma `armar.sh`, que dice dónde quedó en GETFACTURA_LIB.
let carpetaLib = Context.environment["GETFACTURA_LIB"] ?? "../../target/release"

let package = Package(
    name: "comun",
    platforms: [.macOS(.v14), .iOS(.v17)],
    products: [
        .library(name: "Comun", targets: ["Comun"]),
        .library(name: "Apoyo", targets: ["Apoyo"]),
    ],
    targets: [
        .systemLibrary(name: "CGetfactura"),
        .target(
            name: "Comun",
            dependencies: ["CGetfactura"],
            linkerSettings: [
                .unsafeFlags(["-L\(carpetaLib)"]),
                .linkedLibrary("getfactura_puente"),
            ]
        ),
        // Para las pruebas de aquí y las del Mac.
        .target(name: "Apoyo", dependencies: ["Comun"]),
        .testTarget(name: "ComunTests", dependencies: ["Comun", "Apoyo"]),
    ]
)
