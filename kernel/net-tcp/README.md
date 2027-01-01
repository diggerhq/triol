# K06-1 · TCP over virtio-net

Claimed on worker/K06-1. K06 at 97755465928cea07d8d71155c8bbcfe1655182d3
has no en0 protocol hook. Reproduce from the repository root with
`git show 9775546592:kernel/net/src/stack.rs | sed -n '932,950p'`.
This crate supplies its own socket trait pending K06 integration.
