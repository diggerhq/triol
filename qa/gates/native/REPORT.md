# G2 independent evaluation

Claimed by the G2 evaluator (cs_bzykrb35g5axtjq3), independent of the implementation chain.
Clean main checkout 138c158b97546df437fc69261965fa3b83f9cc59.
The retrieved 34,632 bytes match the frozen native SHA-256
`ee6089470ea3569c36e44cbd30689b81fe24118775adcaad2b5f2c332bcf6b6b`.

## Reference

The frozen reference records macOS 27.2.1 (26B131), arm64, translation disabled,
16 KiB pages. G2 asks for the native version and a second guest run. The two
native sessions supply the version, so no new Mac was provisioned.

`git diff --exit-code 89bb776b HEAD -- fixtures/native qa/reference` is clean.
The accepted pid-marker-v0 rule remains unchanged. The guest grader joins writes
per descriptor and compares decoded bytes directly, including errors. It checks
exit and signal separately. G1 records a pass in qa/gates/raw/grade.json.

## E07 rung 3

[Play the cast](e07/r3-b6e10b4b/demo.cast) with asciinema. The separate
guest-only challenge boot uses the shared C07 adapter and `enforce-main`
without diagnostic output. The only further changes in the temporary test
driver were to pass the reserved input page's 16 bytes as a UTF-8 argument
to the echo operation instead of hex encoding them. Before issuing a ticket,
sample random 32-byte seeds until A08 derives valid NUL-free UTF-8. This
ensures the challenge fits argv. No seed was selected on guest behavior.

E07 issued a fresh rung 3 ticket, ran QEMU directly with input address
0x41000000 and [this sequence](e07/expect.json), then verified and consumed
the ticket. Both layouts returned the challenge and LF, exited zero, rejected
the two invalid launches and cleaned up. The recording contains only boot
and serial protocol data. It is separate from the private native matrix.
