# N04-1 Foundation files host vectors

From the repository root on Linux with Git, rustc 1.90+, a linker and Python 3.10+:

```sh
qa/foundation-files/check.sh
qa/foundation-files/check.sh --probe  # expected compile failure at this pin
```

The script fetches the exact N04 PR #269 commit if absent (pre-fetch with
`git fetch origin 38c74c2dbc01c27262766b6b21fb1fa8eb2dede5` for offline runs).
It extracts only lib.rs and defaults.rs into temporary storage. No checkout
or edits of N04. The probe proposes a Rust entry point for recursive
enumeration with skipsPackageDescendants (bit 1). Its spelling is provisional.
N04 exposes only exists, create_directory and contents on FileManager.

## Reading the result

* host.rs links the actual pinned library. It tests absolute UTF-8 URL
  escaping, malformed input, directory creation, binary contents, Linux
  ENOENT and private v0 path references. A rename invalidates the private
  token. Native file references should still identify the moved file.
* vectors.json holds hand-written v0 expectations. model.py runs those
  against temporary Linux fixtures only. Each key selects a scenario.
  Enumeration values are [options, sorted relative paths]. Transfer values
  are the complete surviving filenames and contents with optional error or
  identity checks. Times are Unix seconds and modes are decimal.
* The model uses lexical normalization, an open inode for same-directory
  reference tracking, stat fields, single-file transfers and a retained
  backup option. Cocoa mappings are provisional (read missing 260, write
  exists 516). No atomicity, ACL, cross-volume or native error claims.
  Enumeration models dot files and .app packages. The symlink points to
  a sibling within the fixture. The mutant changes only traversal and
  must fail skip_packages_no_follow specifically on alias/leak.
* A green run covers the two real tests and model consistency. N04 still
  needs native references, standardization, resource and attribute lookups,
  transfers, Cocoa errors and enumeration. Replace model calls with the
  real adapter as APIs land and rerun the mutation against that enumerator.
  No guest, SDK or Mac results.

Original Apache-2.0 tests based on the pinned public Rust surface and Apple
interface documentation for [NSURL](https://developer.apple.com/documentation/foundation/nsurl),
[URLResourceValues](https://developer.apple.com/documentation/foundation/urlresourcevalues),
[FileManager](https://developer.apple.com/documentation/foundation/filemanager),
[enumeration options](https://developer.apple.com/documentation/foundation/filemanager/directoryenumerationoptions)
and [CocoaError](https://developer.apple.com/documentation/foundation/cocoaerror).
No external implementation or reference captures imported.
