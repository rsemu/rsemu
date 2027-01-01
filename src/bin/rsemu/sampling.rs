//! Device samples at exact virtual deadlines in a headless run.

use super::{GlobalTime, Machine};
use rsemu_core::device::Diagnostic;
use rsemu_host::diagnostics::{self, Condition};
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

pub(super) struct Stop {
    pub(super) path: String,
    pub(super) field: String,
    /// None means any change from the initial value.
    pub(super) condition: Option<Condition>,
    pub(super) period: GlobalTime,
}

/// Conditions on the same device must see the same observation. A report
/// at that instant can reuse it too. Never retain it across guest execution.
struct Observation<'a> {
    path: &'a str,
    fields: Option<Vec<Diagnostic>>,
}

struct Watch<'a> {
    request: &'a Stop,
    observation: usize,
    condition: Condition,
    due: GlobalTime,
}

impl Observation<'_> {
    fn read(&mut self, machine: &Machine, field: &str) -> Result<&Diagnostic, String> {
        let fields = match &mut self.fields {
            Some(fields) => fields,
            slot => slot.insert(
                diagnostics::fields(machine, self.path).map_err(|e| format!("--stop-when: {e}"))?,
            ),
        };
        fields.iter().find(|f| f.name == field).ok_or_else(|| {
            format!(
                "--stop-when: no diagnostic `{}` for `{}`",
                field.escape_debug(),
                self.path.escape_debug()
            )
        })
    }
}

impl Watch<'_> {
    fn matches(&self, value: &Diagnostic) -> Result<bool, String> {
        self.condition.matches(&value.value).map_err(|e| {
            format!(
                "--stop-when {}.{value}: {e}",
                self.request.path.escape_debug()
            )
        })
    }
}

struct Device<'a> {
    request: &'a Sample,
    observation: Option<usize>,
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
    watches: Vec<Watch<'a>>,
    observations: Vec<Observation<'a>>,
    output: Vec<u8>,
}

impl<'a> Schedule<'a> {
    pub(super) fn new(
        requests: &'a [Sample],
        stops: &'a [Stop],
        machine: &Machine,
    ) -> Result<Self, String> {
        let start = machine.now();
        let mut watches = Vec::with_capacity(stops.len());
        let mut observations: Vec<Observation<'a>> = Vec::new();
        for request in stops {
            let observation = observations
                .iter()
                .position(|o| o.path == request.path)
                .unwrap_or_else(|| {
                    observations.push(Observation {
                        path: &request.path,
                        fields: None,
                    });
                    observations.len() - 1
                });
            let initial = observations[observation].read(machine, &request.field)?;
            let watch = Watch {
                request,
                observation,
                condition: request
                    .condition
                    .clone()
                    .unwrap_or_else(|| Condition::Different(initial.value.clone())),
                due: start,
            };
            // Check the types of every condition, even if the first matches.
            watch.matches(initial)?;
            watches.push(watch);
        }
        Ok(Self {
            watches,
            devices: requests
                .iter()
                .map(|request| Device {
                    request,
                    observation: observations.iter().position(|o| o.path == request.path),
                    due: start,
                    previous: Vec::new(),
                })
                .collect(),
            observations,
            output: Vec::new(),
        })
    }

    pub(super) fn deadline(&self, end: GlobalTime) -> GlobalTime {
        self.devices
            .iter()
            .map(|d| d.due)
            .chain(self.watches.iter().map(|w| w.due))
            .fold(end, GlobalTime::min)
    }

    /// Return true on the first match. Include the final device samples
    /// exactly once even if a regular deadline coincides with the stop.
    pub(super) fn report(&mut self, machine: &Machine, last: bool) -> Result<bool, String> {
        let now = machine.now();
        self.output.clear();
        let mut matched = false;
        for watch in &mut self.watches {
            if !last && now < watch.due {
                continue;
            }
            let value = self.observations[watch.observation].read(machine, &watch.request.field)?;
            if watch.matches(value)? {
                writeln!(
                    self.output,
                    "rsemu: matched {}.{value} at @{}",
                    watch.request.path.escape_debug(),
                    now.raw()
                )
                .map_err(|e| e.to_string())?;
                matched = true;
                break;
            }
            watch.due = now.saturating_add(watch.request.period);
        }
        if last && !matched && !self.watches.is_empty() {
            writeln!(self.output, "rsemu: no condition matched by @{}", now.raw())
                .map_err(|e| e.to_string())?;
        }
        let last = last || matched;
        for device in &mut self.devices {
            if !last && now < device.due {
                continue;
            }
            let request = device.request;
            let path = &request.path;
            let fields = match device
                .observation
                .and_then(|i| self.observations[i].fields.take())
            {
                Some(fields) => fields,
                None => diagnostics::fields(machine, path)
                    .map_err(|e| format!("{}: {e}", request.flag()))?,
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
        for observation in &mut self.observations {
            observation.fields = None;
        }
        // Stderr is unbuffered. Publish a complete instant together, with no
        // lock or system call at all when no observed fields changed.
        if !self.output.is_empty() {
            io::stderr()
                .write_all(&self.output)
                .map_err(|e| format!("device sampling: {e}"))?;
        }
        Ok(matched)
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
