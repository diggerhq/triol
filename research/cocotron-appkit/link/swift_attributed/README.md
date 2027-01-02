# Attributed text for Ghostty

Use #857 (4870420e) with #862 (175385ff). Append the following once to
the shared Foundation build, with LINK pointing at the parent directory.
Keep its default Localization.swift and any other selected sources.

```sh
--source "$LINK/swift_url/URL.swift" --underlying-module "$LINK/swift_url/underlying" \
--source "$LINK/swift_attributed/AttributedString.swift" \
--source "$LINK/swift_attributed/Markdown.swift"
```

Consumers need the same Foundation.swiftmodule and Clang module search
paths. Never add diagnostic/ to the SDK. This group owns the two CharacterView
String conversions (565 and 580). Omit those from any separate String source.
The localized initializer uses #857's default resource resolution, including
interpolated String values. There is no translation catalog lookup here.
Markdown's optional baseURL requires #862's actual URL type even for nil.

SwiftUI owns Text.init and the FontAttribute and ForegroundColorAttribute
metadata and conformances. Build those against this module's AttributeScopes
and AttributedStringKey (Hashable Value and static String name). A renderer
can query text[range][Key.self] using those same keys. Mixed or absent values
return nil. No rendering or binary compatibility with unrelated conformers
is established. The protocols implement the requirements used here only.

## Check

From here with Python 3.12, Swift 6.4.2, LLVM 21 and the pinned arm64 slice
from integration/ghostty, run the first command for host and diagnostic
evidence. The second checks the shared SDK image without rebuilding it.

```sh
python3 -B check.py "$THIN" --localization "$LINK/swift_foundation/Localization.swift" \
    --url "$LINK/swift_url"
python3 -B check.py "$THIN" --linked "$OUT/Foundation"
```

Use the two source directories from the PRs above if absent on main.
Host mode uses #862's Linux helpers (expect library evolution warnings)
and a separately linked client. It checks composed characters, partial and
empty ranges, adjacent grapheme joins, copy isolation, layered writes,
key removal, localized interpolation and Markdown fallback. Removing the
library must fail to link the client.

The matrix matches slots 440–461, 466–468, 477, 565 and 580 at ordinal 4.
Only 565, String.init(_characters:), is weak. The object diagnostic uses
../swift_interface.py and a minimal NSObject declaration. It requires
all 28 names in both the provider and an independent ARM64 client and none
in the shared localization plus URL baseline. Preserve all baseline names.
Selected call sites in the unchanged slice (llvm-objdump --macho -d) are

- 10004ab68 returns the range modification continuation and borrowed
  substring in x0/x1. 10004ab94 sets the typed key with self in x20.
- 10004ac48 passes the index offset and protocol witness to the extension.
- 1000e5200 supplies indirect Markdown options and optional URL, a result
  pointer in x8 and error register x21. The caller falls back to plain text.

## Scope and sources

Original Apache-2.0 implementation. Interface references from swift-foundation
3b2296d9 Sources/FoundationEssentials/AttributedString (Apache-2.0 with
Swift Runtime Library Exception). Its full implementation needs private
collections and rope modules absent from #857. Darling Foundation 4bca94dd
NSAttributedString.h and NSAttributedString.m supply intent bits and key
spelling. NSAttributedStringMarkdown.m relies on a dynamically located
_DarlingFoundationMarkdownParser and returns unsupported without it.
See CREDITS.md for upstream notices. No external source included.

The value model targets short UI strings, storing attributes per grapheme.
The inline parser handles plain text, strong spans and single-backtick code
including the nested combination in MIT Ghostty 83fb9562
Ghostty.ChildExitedMessage.swift. Unsupported links, unmatched delimiters,
non-default options and non-nil base URLs throw so the caller can use its
plain text fallback. This is a limited inline subset, without a CommonMark
block parser or full delimiter rules. CommandPalette.swift motivates the
overlapping font and color tests. No guest or shared SDK execution claimed.
