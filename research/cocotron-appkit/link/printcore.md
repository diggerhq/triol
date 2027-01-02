# AppKit print dependencies on ARM64

Use LLVM 21.1.8 with the [414-object baseline](README.md) and a new output directory.

```sh
python3 -IB link/printcore.py "$scratch/src" "$scratch/work" "$scratch/print"
```

NSPageLayout, NSPrintInfo and NSPrintOperation collectively import 39
PrintCore calls. Build PMPageFormat.c, PMPaper.c, PMPrintSettings.c and
PMSession.c from the pinned Darling ApplicationServices/PrintCore tree
in scratch. The sources carry GPL-3.0-or-later notices. Exclude the
PrintCore.m stubs. The upstream DARLING_NO_OS_LOG option avoids the
optional log header. The private logging helper is outside the export list.

PrintCore.inputs records the objects and export list for independent
linking. The diagnostic library has 28 flat imports including the PDF
context calls. AppKit retains 5,444 exports and 1,021 flat imports.
All 39 print calls must bind to ordinal two. Removing the PrintCore
provider must fail the comparison. Repeat with --jobs 1 in a new
directory to compare with the parallel build.

Both isolated strict links fail. Keep the diagnostic images on the host.
The session code targets PDF files. This check exercises neither PDF
generation nor printer access.
