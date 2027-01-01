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
