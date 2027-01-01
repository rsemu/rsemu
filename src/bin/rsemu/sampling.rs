//! Device samples at exact virtual deadlines in a headless run.

use super::{GlobalTime, Machine};
use std::io::{self, Write};

#[derive(Debug)]
pub(super) struct Sample {
    pub(super) path: String,
    pub(super) period: GlobalTime,
}

/// The first sample is taken after any snapshot load. Later ones are
/// scheduled from that clock reading, independently for each device.
pub(super) struct Schedule<'a> {
    due: Vec<(&'a Sample, GlobalTime)>,
}

impl<'a> Schedule<'a> {
    pub(super) fn new(requests: &'a [Sample], start: GlobalTime) -> Self {
        Self {
            due: requests.iter().map(|request| (request, start)).collect(),
        }
    }

    pub(super) fn deadline(&self, end: GlobalTime) -> GlobalTime {
        self.due.iter().fold(end, |time, (_, due)| time.min(*due))
    }

    pub(super) fn report(&mut self, machine: &Machine, last: bool) -> Result<(), String> {
        let now = machine.now();
        for (request, due) in &mut self.due {
            if !last && now < *due {
                continue;
            }
            let path = &request.path;
            let entry = machine.device(path).ok_or_else(|| {
                format!("--sample-device: no device at `{}`", path.escape_debug())
            })?;
            let fields = {
                let _guard = machine.stop_the_world();
                entry.device().diagnostics()
            };
            let mut stderr = io::stderr().lock();
            for field in fields {
                writeln!(stderr, "@{} {}.{field}", now.raw(), path.escape_debug())
                    .map_err(|e| format!("--sample-device: {e}"))?;
            }
            *due = now.saturating_add(request.period);
        }
        Ok(())
    }
}
