//! Build EL0 registration calls only after the linker has applied all fixups.
use crate::{GuestStore, StartError};
use alloc::vec::Vec;
use tirol_link_plan::LinkPlan;
use tirol_linker::Program;

pub(crate) type Registration = [u64; 7];

pub(crate) fn registrations(
    plan: &LinkPlan,
    program: &Program,
    store: &GuestStore,
    verified: Option<&tirol_link_plan::Request<'_>>,
) -> Result<Vec<Registration>, StartError> {
    // Register each loaded image once, including inert cycles. Registration
    // precedes all constructors, whose ordering is determined by A12.
    fn visit(plan: &LinkPlan, i: usize, seen: &mut [bool], order: &mut Vec<usize>) {
        if seen[i] {
            return;
        }
        seen[i] = true;
        for dep in &plan.images[i].deps {
            if let Some(j) = dep.image {
                visit(plan, j, seen, order);
            }
        }
        order.push(i);
    }
    let mut order = Vec::new();
    visit(
        plan,
        0,
        &mut alloc::vec![false; plan.images.len()],
        &mut order,
    );
    let mut calls = Vec::new();
    let mut cached = alloc::vec![None; plan.images.len()];
    for i in order {
        let Some(tlv) = &program.images[i].tlv_v0 else {
            continue;
        };
        // Use the same provider as the bound bootstrap, never an unrelated export.
        let descriptors = &plan.images[i]
            .tlv
            .as_ref()
            .ok_or_else(|| StartError::Layout {
                why: "missing TLV bind plan".into(),
            })?
            .descriptors;
        let first = descriptors.first().ok_or_else(|| StartError::Layout {
            why: "missing TLV bootstrap".into(),
        })?;
        if descriptors.iter().any(|d| d.thunk.from != first.thunk.from) {
            return Err(StartError::Layout {
                why: "mixed TLV bootstrap providers".into(),
            });
        }
        let t = &tlv.template;
        let provider = &program.images[first.thunk.from];
        let slot = &mut cached[first.thunk.from];
        let pc = if let Some(pc) = *slot {
            pc
        } else {
            let symbol = "_tirol_tlv_register";
            let resolved = if let Some(req) = verified {
                match tirol_linker::plan_aliases_with_function(store, req, &provider.path, symbol) {
                    Ok((checked, pc)) if &checked == plan => pc,
                    Ok(_) => {
                        return Err(StartError::Layout {
                            why: "TLV lookup changed link plan".into(),
                        })
                    }
                    Err(tirol_linker::LoadError::NoSuchSymbol { .. }) => None,
                    Err(e) => return Err(StartError::Load(e)),
                }
            } else {
                program.lookup(store, &provider.path, symbol).ok()
            };
            // Mappings are disjoint. A re-export into another image must
            // never supply the registrar for this bootstrap.
            let pc = resolved
                .filter(|pc| {
                    pc % 4 == 0
                        && provider.mapped.iter().any(|m| {
                            m.perm & 4 != 0
                                && pc
                                    .checked_sub(m.va)
                                    .and_then(|off| off.checked_add(4))
                                    .is_some_and(|end| end <= m.len)
                        })
                })
                .unwrap_or(0);
            *slot = Some(pc);
            pc
        };
        calls.push([
            pc,
            t.va,
            t.init_size,
            t.total_size,
            t.align_log2 as u64,
            tlv.descriptors,
            tlv.count,
        ]);
    }
    Ok(calls)
}
