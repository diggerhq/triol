# Sparkle WebKit script and configuration subset

Use the signed standalone inputs from ../service/README.md, with Darling
2e20fd3d and kernel 61abd390. Run here with a fresh output directory.

```
python3 -IB check.py CACHE RUNTIME SRC SDK S1.args TSTART KERNEL FRESH SPARKLE
```

Sparkle binds seven Objective-C class references from WebKit. This experiment
builds the implemented ARM64 configuration and script classes from pinned
Darling sources, excluding the legacy preference fallback for unknown
selectors. Removing the provider must lose exactly five names. Recompiling
the same client with REQUIRE_VIEWS must still lose WKWebView and WebView.

Both standalone layouts exited 37 after testing JavaScript preference
changes, immutable source capture, injection time and main-frame flags,
ordered scripts and removal, configuration copy sharing, default rule store
identity and a separate URL store. No script runs and no rules are compiled.

Keep the partial provider out of the Ghostty plan. The local framework's
WKWebView.m selects WKUnavailableWebViewBackend without a registered engine.
Legacy WebView.m looks for WKRRemoteView, whose runner requires the real
WebKit build (Runner/CMakeLists.txt). The external WebKit submodule at
30ac25c3 is absent from these installed SDK inputs. Neither unavailable
rendering nor proxy class names establish a working HTML view.

## Release notes

Run `python3 -IB calls.py SPARKLE` on the pinned thin image to decode direct
selector stubs in the two initialization and release-note paths. These are
static calls, including helpers and callbacks. They do not show which path
ran. Check delegate implementations with `llvm-objdump --macho --objc-meta-data`.

* SULegacyWebView initializes WebView at 0x25db8, sets preferences and
  policy, frame-load and UI delegates, then addresses mainFrame for
  loadHTMLString:baseURL: (0x28c8) and loadData:MIMEType:textEncodingName:baseURL:
  (0x2984). It uses stopLoading: and setDrawsBackground:. Frame callbacks
  check parentFrame. Navigation can use or ignore the request.
* SUWKWebView installs user scripts and a controller, calls
  initWithFrame:configuration: (0x2758c) and setNavigationDelegate:.
  The script initializer helper at 0x5288 passes injection time 1 and
  main-frame-only true. At 0x4a6c it requests compilation of the
  sparkle-updater block rule. The callback dispatches to the main queue
  and adds a returned rule at 0x51d8 or logs an error before continuing.
  Loads use loadHTMLString:baseURL: (0x4ac8) and
  loadData:MIMEType:characterEncodingName:baseURL: (0x4c94).
  It checks support for _setDrawsBackground: and uses stopLoading.
  Delegate methods handle finish, error and process termination. The
  decision block receives allow or cancel at 0x502c. Neither path's
  NSWorkspace openURL: branch was executed.

First missing build input in this SDK checkout is the top-level
`src/external/WebKit/CMakeLists.txt` at the Darling gitlink
`30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1`. The upstream
[build recipe](https://github.com/darlinghq/darling-webkit/blob/30ac25c3dc8b3ddf0b06ae46f83d0097aa4becb1/darling/CMakeLists.txt#L249-L266)
requires JavaScriptCore, WebCore, WebKitLegacy, WebKit and the web,
network and GPU processes. The signed standalone set lacks these.
Rendered pixels, navigation and unsupported-operation behavior remain
untested. No fallback view was supplied.
