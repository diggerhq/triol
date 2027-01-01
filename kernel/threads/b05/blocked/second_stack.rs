//! BLOCKED (minimal failing example for the coordinator): a second thread
//! needs its own stack and guard page in the task's address space, but B05
//! exposes the space only as `&AddressSpace` (`Task::space`) and its `Backend`
//! has no map-guard or unmap, so F03 cannot map (or later free) a thread stack.
//! Needs one of: `Task::space_mut` plus A06 `map_zeroed`/`map_guard`/`unmap`,
//! or `Backend::{map_guard, unmap}` with a `Task` method taking `be`.
//! run.sh copies this into tests/ and expects it NOT to compile.
use tirol_memory::Perm;
use tirol_tasks::{Backend, Task};

#[allow(dead_code)]
fn map_thread_stack<const P: usize>(task: &mut Task<P>, be: &mut impl Backend, top: u64) {
    let page = be.granule().size();
    be.map_zeroed(task.space_mut(), top - page, page, Perm::READ | Perm::WRITE)
        .unwrap();
    be.unmap(task.space_mut(), top - page, page).unwrap();
}
