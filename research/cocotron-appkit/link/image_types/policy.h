// SPDX-License-Identifier: Apache-2.0
// One-way process policy. No cached decision in an individual source.
enum { Software = 1, Restricted = 2 };
static unsigned policy;

static void enablePolicy(unsigned bits)
{
    __atomic_fetch_or(&policy, bits, __ATOMIC_SEQ_CST);
}

static unsigned effectivePolicy(bool requested)
{
    return __atomic_load_n(&policy, __ATOMIC_SEQ_CST)
        | (requested ? Restricted | Software : 0);
}
