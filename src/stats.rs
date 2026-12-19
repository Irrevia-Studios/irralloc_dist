#![allow(
    clippy::arithmetic_side_effects,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    reason = "Snapshot loops bound array indices; configured reservations bound byte counters and statistical event counters wrap explicitly."
)]
use crate::{config, geometry as g, os, state};
use core::{
    ffi::c_void,
    fmt::{self, Write},
};
struct FileWriter {
    file: *mut c_void,
}
#[allow(
    clippy::missing_trait_methods,
    clippy::renamed_function_params,
    reason = "Default formatting methods delegate to the checked write_str boundary; text names its buffer."
)]
impl Write for FileWriter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        // SAFETY: The ABI caller supplies a valid writable FILE for this call; text is a live
        // bounded slice and fwrite cannot retain its buffer. All allocator locks/access
        // scopes were released before output.
        if unsafe { os::fwrite(text.as_ptr().cast(), 1, text.len(), self.file) } == text.len() {
            Ok(())
        } else {
            Err(fmt::Error)
        }
    }
}
fn snapshot(arena: usize) -> [[u64; 4]; g::CLASSES] {
    let mut bins = [[0u64; 4]; g::CLASSES];
    if config::STATS
        && let Some(s) = state::existing()
    {
        let _access = os::Access::open();
        for (class, data) in bins.iter_mut().enumerate() {
            let c = s.classes[arena * g::CLASSES + class].lock();
            *data = [
                c.nmalloc,
                c.ndalloc,
                u64::try_from(c.slab_allocated)
                    .unwrap_or_else(|_| os::fatal("unsupported statistic width")),
                u64::try_from(c.allocated)
                    .unwrap_or_else(|_| os::fatal("unsupported statistic width")),
            ];
        }
    }
    bins
}
/// # Safety
/// `file` must be a live writable FILE for this call. The caller must hold the
/// stream lock and serialize closing or replacing it. Output callbacks may
/// allocate after snapshots unlock. Cancellation must remain disabled until all
/// formatting frames return, and callbacks must not unwind, exit or jump across
/// these Rust frames.
pub unsafe fn write(file: *mut c_void) -> i32 {
    let mut large = 0;
    let mut isolated = [0u64; 4];
    let sample_totals = if config::STATS
        && let Some(s) = state::existing()
    {
        let _access = os::Access::open();
        large = s.large.lock().allocated;
        // SAFETY: Metadata access is open and the domain mutex protects its permanent initialized
        // registry; class values are read only under their own gates and copied before
        // FILE callbacks.
        unsafe {
            s.domains.lock().visit(|class| {
                let c = class.lock();
                for (i, value) in [
                    c.nmalloc,
                    c.ndalloc,
                    u64::try_from(c.slab_allocated)
                        .unwrap_or_else(|_| os::fatal("unsupported statistic width")),
                    u64::try_from(c.allocated)
                        .unwrap_or_else(|_| os::fatal("unsupported statistic width")),
                ]
                .iter()
                .enumerate()
                {
                    isolated[i] = isolated[i].wrapping_add(*value);
                }
            });
        }
        let samples = s.samples.lock();
        [samples.mapped, samples.allocated]
    } else {
        [0usize; 2]
    };
    let mut output = FileWriter { file };
    let result = (|| -> fmt::Result {
        writeln!(output, "<malloc version=\"irralloc-1\">")?;
        if config::STATS {
            for arena in 0..g::ARENAS {
                // Snapshots were never globally atomic. Bound stack use to one
                // arena and release every class/access guard before FILE output.
                let bins = snapshot(arena);
                writeln!(output, "<heap nr=\"{arena}\">")?;
                for (class, &data) in bins.iter().enumerate() {
                    if data == [0; 4] {
                        continue;
                    }
                    writeln!(
                        output,
                        "<bin nr=\"{}\" size=\"{}\"><nmalloc>{}</nmalloc><ndalloc>{}</ndalloc><slab_allocated>{}</slab_allocated><allocated>{}</allocated></bin>",
                        class,
                        g::SIZES[class],
                        data[0],
                        data[1],
                        data[2],
                        data[3]
                    )?;
                }
                writeln!(output, "</heap>")?;
            }
            writeln!(
                output,
                "<heap nr=\"{}\"><allocated_large>{}</allocated_large></heap>",
                g::ARENAS,
                large
            )?;
            writeln!(
                output,
                "<isolated><nmalloc>{}</nmalloc><ndalloc>{}</ndalloc><slab_allocated>{}</slab_allocated><allocated>{}</allocated></isolated>",
                isolated[0], isolated[1], isolated[2], isolated[3]
            )?;
            writeln!(
                output,
                "<sampled><mapped>{}</mapped><allocated>{}</allocated></sampled>",
                sample_totals[0], sample_totals[1]
            )?;
        }
        writeln!(output, "</malloc>")?;
        Ok(())
    })();
    if result.is_err() { -1 } else { 0 }
}
