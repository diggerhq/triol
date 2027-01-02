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
