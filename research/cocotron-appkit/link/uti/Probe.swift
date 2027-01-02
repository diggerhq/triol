// SPDX-License-Identifier: Apache-2.0
import UniformTypeIdentifiers

@_cdecl("main")
public func run() -> Int32 {
    guard UTType.data.identifier == "public.data",
          UTType.executable.identifier == "public.executable",
          UTType.unixExecutable.identifier == "public.unix-executable",
          UTType.application.identifier == "com.apple.application",
          UTType.folder.identifier == "public.folder",
          UTType.script.identifier == "public.script",
          UTType.plainText.identifier == "public.plain-text" else { return 41 }
    let declared = UTType(exportedAs: "org.tirol.document", conformingTo: .data)
    guard declared.identifier == "org.tirol.document",
          declared._bridgeToObjectiveC() === declared._bridgeToObjectiveC() else { return 42 }
    guard UTType("") == nil else { return 43 }

    // Exercise every database-backed operation even if the first lookup fails.
    let text = UTType.plainText
    var failures: Int32 = 0
    if UTType("public.plain-text")?.identifier != text.identifier { failures |= 1 }
    if !text.conforms(to: .data) { failures |= 2 }
    if UTType(filenameExtension: "txt")?.identifier != text.identifier { failures |= 4 }
    if text.preferredMIMEType != "text/plain" { failures |= 8 }
    if UTType(mimeType: "text/plain")?.identifier != text.identifier { failures |= 16 }
    return failures == 0 ? 37 : 64 + failures
}
