# U04-2-2 · CoreText metrics

Claimed on worker/U04-2-2 against [the brief](../../../first-wave/next/U04-2-2.md).
Host integration only. The coordinator owns the shared brief and queue.

The U04-2 scalar callback has no offset or text. For example, the first
U+1F469 in both "👩" and "👩‍💻" receives identical arguments. Even perfect
advances cannot stop its character wrapper breaking between the regional
indicators of 🇺🇸 at width 1. A separate full-layout entry point must supply
indivisible clusters and map the results back to logical UTF-16 offsets.
