"""Controls for the SDK shims of the shared Foundation's interop modules."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from link.ui_routing import shims

NARROW = """// SPDX-License-Identifier: Apache-2.0
#include <objc/NSObject.h>
#pragma clang assume_nonnull begin
@interface NSString : NSObject
- (const char *)UTF8String;
@end
typedef NSString *NSURLResourceKey __attribute__((swift_wrapper(struct)));
@class NSError;
@interface NSURL : NSObject <NSObject>
+ (nullable instancetype)URLWithString:(NSString *)text;
@end
@interface NSDate
@end
@interface NSString (TirolString)
- (unsigned long)length;
@end
@protocol NSLocking
- (void)lock;
@end
@protocol NSCopying;
@protocol TirolText
- (const char *)UTF8String;
@end
typedef struct _NSRange { unsigned long location, length; } NSRange;
typedef enum __attribute__((flag_enum, enum_extensibility(open))) NSDataReadingOptions : unsigned long {
    NSDataReadingMappedIfSafe = 1,
} NSDataReadingOptions;
typedef enum TirolMode : int { TirolOn = 1 } TirolMode;
typedef void (*NSHandler)(int);
extern double NSFoundationVersionNumber;
extern double TirolVersion;
double CFAbsoluteTimeGetCurrent(void);
static inline NSURL *_Nullable TURLParse(NSString *text) { return [NSURL URLWithString:text]; }
#pragma clang assume_nonnull end
"""


class Strip(unittest.TestCase):
    def test_declarations(self):
        text = shims.strip(NARROW)
        self.assertTrue(text.startswith("#import <Foundation/Foundation.h>\n"))
        for gone in (
            "@interface NSString : NSObject",
            "NSURLResourceKey",
            "@interface NSURL :",
            "@interface NSDate",
            "@protocol NSLocking",
            "_NSRange",
            "NSDataReadingMappedIfSafe",
            "NSHandler",
            "NSFoundationVersionNumber",
        ):
            self.assertNotIn(gone, text)
        for kept in (
            "#include <objc/NSObject.h>",
            "@class NSError;",
            "@interface NSString (TirolString)\n- (unsigned long)length;\n@end",
            "@protocol NSCopying;",
            "@protocol TirolText\n- (const char *)UTF8String;\n@end",
            "typedef enum TirolMode : int { TirolOn = 1 } TirolMode;",
            "extern double TirolVersion;",
            "double CFAbsoluteTimeGetCurrent(void);",
            "static inline NSURL *_Nullable TURLParse",
            "#pragma clang assume_nonnull end",
        ):
            self.assertIn(kept, text)
        self.assertEqual(text.count("@end"), 2)

    def test_unterminated(self):
        with self.assertRaises(ValueError):
            shims.strip("@interface NSString : NSObject\n")
        with self.assertRaises(ValueError):
            shims.strip("typedef struct { int a; } NSThing\n")

    def test_modules(self):
        text = (
            'module TirolURLInterop {\n    header "Interop.h"\n    export *\n}\n'
            'module Foundation {\n    header "../Interop.h"\n    export *\n}\n'
            'module Darwin [system] {\n  header "libc.h"\n  export *\n}\n'
        )
        kept = shims.modules(text)
        self.assertIn("module TirolURLInterop", kept)
        self.assertNotIn("Foundation", kept)
        self.assertIn('module Darwin [system] {\n  header "libc.h"', kept)
        coding = 'module TirolCoding {\n    requires objc\n    header "Coding.h"\n    export *\n}\n'
        self.assertEqual(shims.modules(coding), coding)
        several = 'module X {\n  requires objc, !cplusplus\n  header "a.h"\n}\n'
        self.assertEqual(shims.modules(several), several)
        for bad in ('module X { umbrella "." }\n', 'module X { header "a.h" }\nexplicit\n',
                    'module X { requires }\n', 'module X { requires objc, }\n',
                    'module X { requires objc\n textual header "a.h" }\n',
                    'module X { requires objc config_macros A }\n'):
            with self.assertRaises(ValueError):
                shims.modules(bad)

    def test_build(self):
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            source = work / "swift_url"
            (source / "underlying").mkdir(parents=True)
            (source / "Interop.h").write_text(NARROW)
            (source / "module.modulemap").write_text('module TirolURLInterop { header "Interop.h" export * }\n')
            (source / "underlying/module.modulemap").write_text('module Foundation { header "../Interop.h" export * }\n')
            (source / "URL.swift").write_text("")
            (out,) = shims.build([source], work / "shims")
            self.assertNotIn("@interface NSURL :", (out / "Interop.h").read_text())
            self.assertIn("TirolURLInterop", (out / "module.modulemap").read_text())
            self.assertEqual((out / "underlying/module.modulemap").read_text(), "")
            self.assertFalse((out / "URL.swift").exists())
            self.assertIn("@interface NSURL :", (source / "Interop.h").read_text())

    def test_darwin(self):
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            source = work / "darwin"
            source.mkdir()
            libc = "#include <stdlib.h>\nextern int NSLibcCount;\n"
            (source / "libc.h").write_text(libc)
            (source / "module.modulemap").write_text('module Darwin [system] {\n  header "libc.h"\n  export *\n}\n')
            (out,) = shims.build([source], work / "shims")
            self.assertEqual((out / "libc.h").read_text(), libc)
            self.assertIn("module Darwin", (out / "module.modulemap").read_text())

    def test_foundation_owned(self):
        owned = ["_$s10Foundation3URLVMa", "_$s10Foundation4DateVMn",
                 "_$s10Foundation16AttributedStringVMn", "_$s10Foundation15AttributeScopesO0B10AttributesVMn"]
        swiftui = ["_$s10Foundation15AttributeScopesO7SwiftUIE0D12UIAttributesVMn",
                   "_$s10Foundation15AttributeScopesO7SwiftUIE7swiftUIAC0D12UIAttributesVmvgZ",
                   "_$s7SwiftUI4TextVMn"]
        self.assertEqual([shims.foundation_owned(n) for n in owned + swiftui], [True] * 4 + [False] * 3)

    def test_header_only(self):
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            mapped, shared = work / "swift_url", work / "shared"
            for d in (mapped, shared):
                d.mkdir()
                (d / "Interop.h").write_text(NARROW)
            (mapped / "module.modulemap").write_text('module TirolURLInterop { requires objc header "Interop.h" }\n')
            out = shims.build([mapped, shared], work / "shims")
            self.assertEqual(shims.flags(out), [
                "-I", str(out[0]), "-Xcc", f"-fmodule-map-file={out[0]}/module.modulemap",
                "-I", str(out[1]),
            ])
            self.assertIn("requires objc", (out[0] / "module.modulemap").read_text())
            self.assertNotIn("@interface NSString :", (out[1] / "Interop.h").read_text())


SDK = """__attribute__((objc_root_class)) @interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
@end
@interface NSURL : NSObject
+ (nullable instancetype)URLWithString:(NSObject *_Nonnull)text;
@property(readonly, nonnull) NSObject *absoluteString;
- (void)sdkOnly;
@end
"""
INTEROP = """__attribute__((objc_root_class)) @interface NSObject
+ (instancetype)alloc;
- (instancetype)init;
@end
@interface NSURL : NSObject
+ (nullable instancetype)URLWithString:(NSObject *_Nonnull)text;
@property(readonly, nonnull) NSObject *absoluteString;
@end
static inline NSURL *_Nullable TURLParse(NSObject *_Nonnull text) { return [NSURL URLWithString:text]; }
"""
FOUNDATION = """public import TirolURLInterop
public struct URL {
    @usableFromInline var url: NSURL
    public init?(_ text: NSObject) {
        guard let url = TURLParse(text) else { return nil }
        self.url = url
    }
    @inlinable public var reference: NSURL { url }
    public var text: NSObject { url.absoluteString }
}
"""
CLIENT = """import Foundation
import SDKFoundation
public func open(_ text: NSObject) -> NSURL? {
    guard let url = URL(text) else { return nil }
    _ = url.text
    url.reference.sdkOnly()
    return url.reference
}
"""


@unittest.skipUnless(shutil.which("swiftc"), "needs swiftc")
class Compile(unittest.TestCase):
    """The ARM64 conflict in miniature: a Swift module built on a narrow
    interop module, then used next to the SDK's declarations."""

    def compile(self, work, interop, *args):
        flags = ["-Xfrontend", "-enable-objc-interop", "-Xcc", "-fobjc-arc", "-module-cache-path", str(work / "cache")]
        return subprocess.run(
            ["swiftc", *flags, "-I", str(work / "out"), "-I", str(interop), "-I", str(work / "sdk"),
             "-Xcc", f"-fmodule-map-file={interop}/module.modulemap", *args],
            capture_output=True, text=True, env=dict(os.environ),
        )

    def test_shim(self):
        with tempfile.TemporaryDirectory() as work:
            work = Path(work)
            for d, files in {
                "sdk": {"SDKFoundation.h": SDK, "module.modulemap": 'module SDKFoundation { header "SDKFoundation.h" export * }\n'},
                "swift_url": {"Interop.h": INTEROP, "module.modulemap": 'module TirolURLInterop { header "Interop.h" export * }\n'},
                "out": {},
            }.items():
                (work / d).mkdir()
                for n, text in files.items():
                    (work / d / n).write_text(text)
            (work / "Foundation.swift").write_text(FOUNDATION)
            (work / "Client.swift").write_text(CLIENT)
            built = self.compile(work, work / "swift_url", "-emit-module", "-enable-library-evolution",
                                 "-module-name", "Foundation", "-emit-module-path", str(work / "out/Foundation.swiftmodule"),
                                 str(work / "Foundation.swift"))
            self.assertEqual(built.returncode, 0, built.stderr)
            client = ["-c", "-module-name", "Client", str(work / "Client.swift")]
            narrow = self.compile(work, work / "swift_url", *client, "-o", str(work / "narrow.o"))
            self.assertNotEqual(narrow.returncode, 0)
            self.assertIn("different definitions in different modules", narrow.stderr)
            (shim,) = shims.build([work / "swift_url"], work / "shims", sdk_header="SDKFoundation.h")
            ok = self.compile(work, shim, *client, "-o", str(work / "shim.o"))
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertTrue((work / "shim.o").stat().st_size > 0)


if __name__ == "__main__":
    unittest.main()
