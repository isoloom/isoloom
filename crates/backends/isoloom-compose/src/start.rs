//! How a Compose file starts, as Compose itself has it. `up --wait` waits for a service to run
//! (or to be healthy, with a healthcheck), and accepts a one-shot service's exit only when
//! another service waits for it to complete (`service_completed_successfully`): a one-shot
//! nothing waits for fails `--wait` by exiting, even with 0. So the jobs nothing running waits
//! for (a machine's `setup` scripts, run once it is up) start after the rest, and Compose's own
//! `wait` waits for them: `up -d --wait` on the long-running services (the jobs they need start
//! with them), then `up -d --no-deps` on those jobs, then `wait` on them, which fails when one
//! does. Each such job is labelled [`JOB_LABEL`], the label a runner (Isothrum) reads to start
//! the file the same way.

use indexmap::IndexMap;

use crate::file::Service;

/// On a job nothing running waits for: started after the rest, then waited for. Isothrum's own
/// label for that, so a runner that knows no generator starts the file the same way.
pub(crate) const JOB_LABEL: &str = "isothrum.job";

/// The lines that start the file with `compose` (e.g. `docker compose -f x`), `up` given
/// `options` too (e.g. ` --build`): everything started and waited for, its jobs included.
pub(crate) fn commands(compose: &str, options: &str, services: &IndexMap<String, Service>) -> Vec<String> {
    let jobs = leaf_jobs(services);
    if jobs.is_empty() {
        return vec![format!("{compose} up -d{options} --wait")];
    }
    let running: Vec<String> = services
        .iter()
        .filter(|(_, s)| s.profiles.is_empty() && !s.runs_once())
        .map(|(n, _)| n.clone())
        .collect();
    let (running, jobs) = (running.join(" "), jobs.join(" "));
    vec![
        format!("{compose} up -d{options} --wait {running}"),
        format!("{compose} up -d --no-deps {jobs}"),
        format!("{compose} wait {jobs}"),
    ]
}

/// The file's header lines that start it with `compose`, built: `Start:  <command>` each.
pub(crate) fn lines(compose: &str, services: &IndexMap<String, Service>) -> Vec<String> {
    commands(compose, " --build", services).into_iter().map(|c| format!("Start:  {c}")).collect()
}

/// Labels each job nothing running waits for [`JOB_LABEL`].
pub(crate) fn mark_jobs(services: &mut IndexMap<String, Service>) {
    for job in leaf_jobs(services) {
        if let Some(s) = services.get_mut(&job) {
            s.labels.insert(JOB_LABEL.to_owned(), "true".to_owned());
        }
    }
}

/// The one-shots outside profiles (a profile's services don't start with `up`) that no
/// long-running service needs, through chains of one-shots, in the file's order.
fn leaf_jobs(services: &IndexMap<String, Service>) -> Vec<String> {
    let started: Vec<(&String, &Service)> = services.iter().filter(|(_, s)| s.profiles.is_empty()).collect();
    let mut needed: Vec<&str> = Vec::new();
    let mut todo: Vec<&str> = started
        .iter()
        .filter(|(_, s)| !s.runs_once())
        .flat_map(|(_, s)| s.depends_on.keys().map(String::as_str))
        .collect();
    while let Some(n) = todo.pop() {
        if needed.contains(&n) {
            continue;
        }
        if let Some(s) = services.get(n) {
            todo.extend(s.depends_on.keys().map(String::as_str));
        }
        needed.push(n);
    }
    started
        .iter()
        .filter(|(name, s)| s.runs_once() && !needed.contains(&name.as_str()))
        .map(|(name, _)| (*name).clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{Condition, Restart, Service};

    /// A service that runs once (`restart: "no"`) or keeps running, in `profiles`, after `deps`.
    fn service(once: bool, profiles: &[&str], deps: &[&str]) -> Service {
        let mut s = Service {
            restart: Some(if once { Restart::No } else { Restart::UnlessStopped }),
            profiles: profiles.iter().map(|p| (*p).to_owned()).collect(),
            ..Service::default()
        };
        for d in deps {
            s.after(*d, Condition::Started);
        }
        s
    }

    fn services(list: &[(&str, Service)]) -> IndexMap<String, Service> {
        list.iter().map(|(n, s)| ((*n).to_owned(), s.clone())).collect()
    }

    #[test]
    fn a_job_nothing_waits_for_is_a_leaf_one_a_needed_one_and_a_profiles_are_not() {
        let jobs = leaf_jobs(&services(&[
            ("web", service(false, &[], &["db", "isoloom-init-web-1"])),
            ("isoloom-init-web-1", service(true, &[], &["isoloom-inputs-web"])),
            ("isoloom-inputs-web", service(true, &[], &[])),
            ("db", service(false, &[], &[])),
            ("seed", service(true, &[], &["db"])),
            ("isoloom-check", service(true, &["check"], &[])),
        ]));
        assert_eq!(jobs, ["seed"]);
        assert_eq!(leaf_jobs(&services(&[("web", service(false, &[], &[]))])), Vec::<String>::new());
    }

    #[test]
    fn without_a_leaf_job_the_start_is_one_up_that_waits() {
        let all = services(&[("web", service(false, &[], &[])), ("isoloom-check", service(true, &["check"], &[]))]);
        assert_eq!(commands("dc", " --build", &all), ["dc up -d --build --wait"]);
    }

    #[test]
    fn leaf_jobs_start_after_the_running_services_then_are_waited_for() {
        let all = services(&[
            ("db", service(false, &[], &[])),
            ("seed", service(true, &[], &["db"])),
            ("web", service(false, &[], &["db"])),
            ("prime", service(true, &[], &["web"])),
            ("isoloom-check", service(true, &["check"], &[])),
        ]);
        assert_eq!(
            commands("dc", "", &all),
            ["dc up -d --wait db web", "dc up -d --no-deps seed prime", "dc wait seed prime"]
        );
    }

    #[test]
    fn a_rendered_file_labels_its_leaf_jobs_and_brings_no_service_of_its_own_for_them() {
        // The store's init job is waited for by the app; the app's by nothing.
        let env = crate::testing::environment(
            "version: 1\nname: leaves\nnetworks: { net: { cidr: 10.71.0.0/24 } }\nmachines:\n  store: { networks: { net: 5 }, app: { image: redis }, setup: [fill.sh] }\n  app: { networks: { net: 6 }, depends_on: [store], app: { image: nginx }, setup: [prime.sh] }\n",
        );
        let file = crate::render::compose_file(crate::backend::ComposeTarget::Docker, &env).expect("renders").file;
        let labelled: Vec<&String> = file.services.iter().filter(|(_, s)| s.labels.contains_key(JOB_LABEL)).map(|(n, _)| n).collect();
        assert_eq!(labelled, ["isoloom-init-app-1"]);
        assert!(
            !file.services.keys().any(|n| n == "isoloom-jobs-done" || n.starts_with("isoloom-probe")),
            "{:?}",
            file.services.keys()
        );
    }
}
