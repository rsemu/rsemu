//! Device samples at exact virtual deadlines in a headless run.

use super::{GlobalTime, Machine};
use rsemu_core::device::Diagnostic;
use std::io::{self, Write};

#[derive(Debug)]
pub(super) struct Sample {
    pub(super) path: String,
    pub(super) period: GlobalTime,
    pub(super) changes: bool,
}

impl Sample {
    pub(super) fn flag(&self) -> &'static str {
        if self.changes {
            "--sample-changes"
        } else {
            "--sample-device"
        }
    }
}

struct Device<'a> {
    request: &'a Sample,
    due: GlobalTime,
    previous: Vec<Diagnostic>,
}

// A device may omit a field or change the order between samples.
// In the usual case every name is still at the same index.
fn unchanged(previous: &[Diagnostic], index: usize, field: &Diagnostic) -> bool {
    previous
        .get(index)
        .filter(|old| old.name == field.name)
        .or_else(|| previous.iter().find(|old| old.name == field.name))
        == Some(field)
}

/// The first sample is taken after any snapshot load. Later ones are
/// scheduled from that clock reading, independently for each device.
pub(super) struct Schedule<'a> {
    devices: Vec<Device<'a>>,
    output: Vec<u8>,
}

impl<'a> Schedule<'a> {
    pub(super) fn new(requests: &'a [Sample], start: GlobalTime) -> Self {
        Self {
            devices: requests
                .iter()
                .map(|request| Device {
                    request,
                    due: start,
                    previous: Vec::new(),
                })
                .collect(),
            output: Vec::new(),
        }
    }

    pub(super) fn deadline(&self, end: GlobalTime) -> GlobalTime {
        self.devices.iter().fold(end, |time, d| time.min(d.due))
    }

    pub(super) fn report(&mut self, machine: &Machine, last: bool) -> Result<(), String> {
        let now = machine.now();
        self.output.clear();
        for device in &mut self.devices {
            if !last && now < device.due {
                continue;
            }
            let request = device.request;
            let path = &request.path;
            let entry = machine.device(path).ok_or_else(|| {
                format!("{}: no device at `{}`", request.flag(), path.escape_debug())
            })?;
            let fields = {
                let _guard = machine.stop_the_world();
                entry.device().diagnostics()
            };
            for (index, field) in fields.iter().enumerate() {
                if request.changes && unchanged(&device.previous, index, field) {
                    continue;
                }
                writeln!(
                    self.output,
                    "@{} {}.{field}",
                    now.raw(),
                    path.escape_debug()
                )
                .map_err(|e| format!("{}: {e}", request.flag()))?;
            }
            if request.changes {
                device.previous = fields;
            }
            device.due = now.saturating_add(request.period);
        }
        // Stderr is unbuffered. Publish a complete instant together, with no
        // lock or system call at all when no observed fields changed.
        if !self.output.is_empty() {
            io::stderr()
                .write_all(&self.output)
                .map_err(|e| format!("device sampling: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_field_order_does_not_create_spurious_changes() {
        let a = Diagnostic::new("a", 1);
        let b = Diagnostic::new("b", 2);
        let previous = [a.clone(), b.clone()];
        assert!(unchanged(&previous, 0, &b));
        assert!(unchanged(&previous, 3, &a));
        assert!(!unchanged(&previous, 0, &Diagnostic::new("b", 1)));
        assert!(!unchanged(&previous, 1, &Diagnostic::new("c", 2)));
        assert!(!unchanged(&[], 0, &a));
    }
}
