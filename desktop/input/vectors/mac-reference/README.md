# Mac reference captures (pending)

Empty on purpose. The brief grades X04 against NSEvent streams captured on a Mac (the reference
profile). No Mac is available to this worker, so none has been captured and none is invented.

What a capture needs (proposed child ticket, owner: reference-environment maintainers):

- macOS arm64 with the U.S., German and Japanese (Romaji) input sources; keyboards typed as
  ANSI, ISO and JIS; natural scrolling on.
- A small original AppKit app with one key window that logs every NSEvent it receives as one
  line in X04's format (`src/encode.rs`: `t=<type> k=<keyCode> f=<modifierFlags> c=<characters>
  i=<charactersIgnoringModifiers>`, pointer and gesture fields likewise).
- The key sequences of `../us.txt`, `../de.txt`, `../jp.txt` typed in order, key by key, one
  capture file per layout: `us.txt`, `de.txt`, `jp.txt` here, plus the OS build and
  keyboard type.

Then `tools/model.py` output (`../expect/*.json`) is compared line by line with these files;
every difference is either a translator fix or a documented divergence in ../../README.md.
