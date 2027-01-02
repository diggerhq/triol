# Host accessibility attachments

Use the [routing recipe](../ui_routing/README.md) with `--accessibility`
and a fresh output directory. It includes the scroll, editor and keyboard
checks. No broad SwiftUI image goes into the guest.

The combined ARM64 export set adds 24 strong names from Ghostty ordinal
22, bringing the count to 529 of 654 with four weak names. The separate
Swift 6 consumer requires 23 of those names directly. Converting a modifier
to an existential requires its witness table instead of the conformance
descriptor bound by Ghostty. That table and the traits and child behavior
descriptors are checked as three additional support exports. They do not
contribute to coverage. The linked framework has 362 imports, 530 binds
and 2,889 rebases.

The Linux client inspects a local semantic tree. It checks localized and
verbatim labels, values and hints, immutable replacement, additive traits,
hidden descendants, ordered grouping and both adjustment directions.
Combining promotes a single adjustment action. Two candidates leave the
parent without an action. A semantic group across siblings keeps each
visual child in the stack. The hidden control still occupies its original
width and draws its original text.

This models static nodes. It does not evaluate deferred geometry readers,
expose a platform accessibility service, or establish private graph layouts
or system trait bit values.
