//! A machine's own process on its Compose service: its command, its working directory, and its
//! healthcheck beside the port probe, written as Compose's own are: with the image's tools.

use isoloom_plan::process::{DEFAULT_INTERVAL, DEFAULT_RETRIES, DEFAULT_START_PERIOD, DEFAULT_TIMEOUT};
use isoloom_plan::{Health, HealthTest, MachinePlan};
use isoloom_render::container::image_ready_test;
use isoloom_spec::model::{CommandLine, Machine};

use crate::file::{Healthcheck, Seconds, Service};
use crate::interpolation::literal;

/// The command (the image's entrypoint runs it) and the working directory, so the command is
/// the machine's process as the image's would be.
pub(super) fn apply(mp: &MachinePlan, svc: &mut Service) {
    let p = &mp.process;
    if let Some(c) = &p.command {
        svc.command = c.argv().iter().map(|a| literal(a)).collect();
    }
    svc.working_dir.clone_from(&p.working_dir);
}

/// The healthcheck of a machine: its port probe and its own healthcheck, with the image's tools
/// (`nc` or bash for a port, `wget` or `curl` for a page) through its `sh`, at its own pace when
/// it has one. A machine with no port to probe whose own check is a program and its arguments
/// runs it as it is (`CMD`), so an image without a shell is checked too. `None` when there is
/// nothing to check.
pub(super) fn healthcheck(m: &Machine, mp: &MachinePlan) -> Option<Healthcheck> {
    let health = mp.process.health.as_ref();
    let test = match health.map(|h| &h.test) {
        Some(HealthTest::Command(CommandLine::Exec(args))) if m.ready_ports().is_empty() => {
            std::iter::once("CMD".to_owned()).chain(args.iter().map(|a| literal(a))).collect()
        }
        _ => {
            let line = image_ready_test(m, health);
            if line.is_empty() {
                return None;
            }
            vec!["CMD-SHELL".into(), literal(&line)]
        }
    };
    let pace = |f: fn(&Health) -> u32, default: u32| health.map_or(default, f);
    Some(Healthcheck {
        test,
        interval: Seconds(pace(|h| h.interval, DEFAULT_INTERVAL)),
        timeout: Seconds(pace(|h| h.timeout, DEFAULT_TIMEOUT)),
        retries: pace(|h| h.retries, DEFAULT_RETRIES),
        start_period: Some(Seconds(pace(|h| h.start_period, DEFAULT_START_PERIOD))),
    })
}
