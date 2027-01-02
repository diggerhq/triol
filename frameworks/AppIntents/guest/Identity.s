// Swift 5 ABI. Static getter dispatch preserves self and both generic arguments.
// The first slot holds the conformance. The only requirement follows it.
.text
.p2align 2
.globl "_$s10AppIntents24PersistentlyIdentifiableP20persistentIdentifierSSvgZTj"
"_$s10AppIntents24PersistentlyIdentifiableP20persistentIdentifierSSvgZTj":
    ldr x16, [x1, #8]
    br x16

.section __TEXT,__const
LModuleName: .asciz "AppIntents"
LProtocolName: .asciz "PersistentlyIdentifiable"

.section __TEXT,__constg_swiftt
.p2align 2
LModule:
    .long 0, 0
    .long LModuleName - .

.globl "_$s10AppIntents24PersistentlyIdentifiableMp"
"_$s10AppIntents24PersistentlyIdentifiableMp":
LProtocol:
    .long 0x30043  // unique Swift protocol, any type, resilient
    .long LModule - .
    .long LProtocolName - .
    .long 0        // no generic signature requirements
    .long 1        // one witness requirement
    .long 0        // no associated type names
.globl "_$s10AppIntents24PersistentlyIdentifiableP20persistentIdentifierSSvgZTq"
"_$s10AppIntents24PersistentlyIdentifiableP20persistentIdentifierSSvgZTq":
    .long 3, 0     // static getter, explicit witness required

.section __TEXT,__swift5_protos,regular,no_dead_strip
.p2align 2
    .long LProtocol - .
