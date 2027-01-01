# Experiments that decide the next work

A specification can describe what is known. Every unresolved assumption needs a check that can prove it wrong. Use this register before allocating more writers.

| Uncertainty | Earliest owner and experiment | Decision if it fails |
|---|---|---|
| Does the virtual machine expose the expected boot profile? | A01 compares entry state, device tree, ELF layout and translation capabilities on two RAM sizes. | Pin another CPU or board and re-probe. Leave a 4 KiB fallback separate. |
| What does an ordinary executable really require before main? | A03 and A12 inspect load commands, CPU subtype, runtime metadata, fixups, imported symbols and transitive libraries before kernel work catches up. C01 repeats this for an ordinary Mac build. | Slice the first missing requirement into a small loader or library test. Freeze the actual artifact and keep unsupported features visible. |
| Can open Darwin userspace be transplanted? | A10 captures a baseline boot and identifies its loader, init, commpage, syscall, services and filesystem assumptions. | Treat it as a comparator only. Build the smallest independent guest library and loader for measured imports. |
| Is published behavior complete? | A02 compares source facts, manual pages and actual reference outcomes. A09 constructs independent positive and negative controls. | Version the observed behavior by OS and CPU. A source-only fact is provisional. Where data is missing label the claim unverified. |
| Can a public kernel test build in our environment? | A09 tries one approved example and audits header and harness requirements. | Write an original black-box probe for the public behavior. Do not make an internal SDK a prerequisite. |
| Can the reference and guest compare the same bytes? | A11 audits fixture rights. C01 and D01 store exact executable digests and outputs for matching inputs. | Block the relevant gate, keep synthetic work running, record exclusions and get a separately approved fixture. |
| Does the implementation generalize? | Independent G2 and G3 evaluators hold back input variants and a second project. Compare data, errors and effects. | Diagnose the earliest cause, add a regression and rotate the holdout. Reject per-binary hacks. |
| Are concurrency and lifetime correct? | F03, F04 and F07 test a finite schedule model and repeat real guest runs with recorded seeds. | Reproduce with one CPU and controlled events. Add SMP only under new tests for memory ordering, shootdowns and scheduling. |
| Does the custom kernel improve CI? | D02 and D04 measure existing runtimes against the same artifacts. P03–P04 run a real build with a broken control and a second hardware profile. | If existing systems already suffice, separate the kernel research goal from the service timeline. If Apple-only build steps dominate, quantify remaining Apple-host minutes. |
| Can a real laptop work? | H01 inventories one board, recovery, firmware, console and boot from removable media. | Change target with evidence. Give each driver an owner after verified board discovery. Do not extrapolate from VirtIO. |
| Can customers safely use it? | P04 inspects isolation boundaries and job lifecycle, separately from compatibility. | Keep trusted workloads only. Require independent review and operations readiness before expanding the trust boundary. |

## Example of how to split a real problem

Suppose an unchanged CLI opens a file, gets the right bytes and still exits unsuccessfully. The first difference could be data returned by a metadata operation. Freeze an input directory and native observations. Give one agent a minimal user program and golden output. Give another the binary layout and an independent offset test. Give the filesystem owner the actual state transition and a separate evaluator the original case. Join on bytes and side effects. Release more work only after the first divergence moves or disappears. If the real cause was an earlier wrong errno, preserve the failing case and change scope.

## Where brute force helps

Generate layout vectors, port small documented calls after policy review, build positive and negative fixtures independently, reduce failing examples and run large regression matrices. Protect the shared invariants of a descriptor table, address space, object lifetime, rights transfer and runtime initialization with one responsible owner each. Agreement between two agents reading the same mistaken assumption is not independent validation.

## Limits of this roadmap

The plan covers a bounded kernel, guest runtime, third-party CLI validation, CI pilot and selected desktop experiment. The general application problem is open-ended. Model a future iOS effort as a separate profile with its own eligible binaries, UIKit and services, evidence, legal review and exit criteria. Neither a successful macOS guest nor an ARM64 processor establishes iOS compatibility. Access to Apple-controlled distribution and services is outside these gates.
