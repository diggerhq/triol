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
) -> Result<Vec<Registration>, StartError> {
    // Match A12's postorder, including images without constructors. The linker
    // bounds the loaded graph to tirol_linker::MAX_IMAGES and A12 rejects cycles.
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
        let pc = program
            .lookup(store, &provider.path, "_tirol_tlv_register")
            .ok()
            .filter(|pc| {
                pc % 4 == 0
                    && provider
                        .mapped
                        .iter()
                        .any(|m| m.perm & 4 != 0 && *pc >= m.va && *pc - m.va < m.len)
            })
            .unwrap_or(0);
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
