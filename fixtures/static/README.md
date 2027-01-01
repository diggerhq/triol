# fixtures/static — A04 synthetic Mach-O payloads

Work in progress (ticket A04). Original AArch64 assembly plus a small Python packer that emits thin
arm64 `MH_EXECUTE` files with one `LC_SEGMENT_64` and one `LC_UNIXTHREAD`, independent of `kernel/image`.
