# R04-1 · ICU 78.3 data for Tirol

Run `runtime/icu-data/check.sh` on little-endian Linux with Bash, GNU make,
GCC/G++, Python 3, curl, CA certificates, tar, gzip, unzip and diffutils.
Set `JOBS` to adjust parallelism (default 8). For offline builds set
`TIROL_ICU_TARBALL` and `TIROL_ICU_DATA_ZIP` to absolute paths to the pinned
releases in PROVENANCE.json. The script prints its temporary directory.
Keep `positive/icudt78l.dat` for staging at `/usr/share/icu/icudt78l.dat`
and retain the extracted `icu/LICENSE` notices with it. No install step runs.

The reference archive is 3,630,848 bytes (85 items, see contents.txt),
89% smaller than the release's 33,107,232 bytes. It targets R04 #244
at the commit in PROVENANCE.json. No R04 checkout is required.

## Scope

E04's `research/v2-demand/ranked/R04.tsv` ranks bound symbols, with no
locale observations. The profile therefore includes root and en, plus
en_US for ICU's C break test and en_US_POSIX for the C host locale.
There is no evidence for a ranking among other languages. Update the
filter, inventory and measured digest together when that input exists.

The filter preserves collation, number and date resources, normalizers,
and break rules. ICU embeds core casing tables and NFC in the library.
The two IBM 943 mappings support the test runner's Shift_JIS startup
check. Dictionary segmentation, transliteration, StringPrep and spoofing
data are outside this profile. ICU can warn about excluded dictionary
and model targets. genrb records dependencies before resource filtering,
so the filter also removes the stale break-tree %%DEPENDENCY metadata.
The exact inventory checks retained rule files and excludes cjdict.

## Evidence boundary

The build omits the prebuilt archive, applies ICU's filter at configure
time, then generates all data twice with the same Linux tools and rules.
The second pass starts without any output tree. Compare every byte,
check the pinned digest and list items with icupkg dependency checks on.
Only the inventory and metadata are committed, never ICU binaries.

Each selected upstream cintltst case runs in a fresh process with ICU_DATA
pointing at a directory containing just the archive. The archive build
links ICU's empty data stub. The control removes only line rules so the
word and sentence checks still succeed. A crash, startup error or unrelated
test failure cannot satisfy the expected line-open diagnostic. See
build.log, positive.log and negative.log in the printed directory.
These checks cover selected services on Linux. Guest loading, Apple
compatibility and CF, Foundation and CoreText integration remain untested.
