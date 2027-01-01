# L03-1 · BSD payload termination

Claim against [the brief](../../first-wave/next/L03-1.md) at 8760202d.
Only this directory is owned here. B02-1 owns chaining.

Minimal gap on this base: set a default B02 TrapFrame's x16 to 521 and
call tirol_bsd::decode(0x56000080, &frame). It yields
Svc(Unsupported(Bsd(521))). Neither tirol_bsd::Outcome::Terminate(6)
nor tirol_traps::Outcome::Terminate(6) exists. B02 RunState only models
Running and Exited. The supervisor needs to retain signal death separately
and consume the task without resuming or emitting EXIT.
