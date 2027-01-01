// swift-tools-version:5.9
// U13 probes. Original Tirol code (Apache-2.0). Built against the imported
// OpenCombine on Linux; on a Mac the same sources build against Apple's Combine
// (ProbeShim picks the module), which is how the Mac reference is captured.
import PackageDescription

let ocPath = Context.environment["U13_OPENCOMBINE"] ?? "../third_party/OpenCombine"

let package = Package(
    name: "U13Probe",
    dependencies: [.package(path: ocPath)],
    targets: [
        .target(name: "ProbeShim", dependencies: [
            .product(name: "OpenCombine", package: "OpenCombine", condition: .when(platforms: [.linux])),
            .product(name: "OpenCombineDispatch", package: "OpenCombine", condition: .when(platforms: [.linux])),
        ]),
        .executableTarget(name: "combine-probe", dependencies: ["ProbeShim"]),
        .executableTarget(name: "cancel-probe", dependencies: ["ProbeShim"]),
    ]
)
