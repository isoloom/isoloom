use isoloom_plan::{Health, HealthTest};
use isoloom_spec::model::{CommandLine, Target};

use super::{copied_from_project, exec_runner, host_environment, init_names, probe, project_variables, ready_test, variable};
use crate::testing;

/// `web` serves two ports (one dormant) and has two setup jobs; `api` waits for `db`, whose job
/// a running service therefore waits for; `web`'s own project file has a mode.
const SPEC: &str = r"
version: 1
name: c
networks: { lan: { cidr: 10.9.0.0/24 } }
machines:
  web:
    networks: { lan: 10 }
    ports: { site: 80, admin: { port: 8080, dormant: true } }
    setup: [a.sh, b.sh]
    files:
      - { path: /etc/web.conf, source: conf/web.conf, mode: '0600' }
      - { path: /etc/plain.conf, source: conf/plain.conf }
      - { path: /etc/inline.conf, content: x, mode: '0600' }
    app: { image: nginx }
  db: { networks: { lan: 20 }, ports: { pg: 5432 }, setup: [seed.sh], app: { image: postgres } }
  api: { networks: { lan: 30 }, depends_on: [db], app: { image: api } }
";

#[test]
fn the_probe_tries_each_port_but_the_dormant_ones() {
    let spec = testing::spec(SPEC);
    assert_eq!(probe(&spec.machines["web"]), "/.isoloom-probe/busybox nc -z -w 2 127.0.0.1 80");
    assert_eq!(probe(&spec.machines["api"]), "");
}

#[test]
fn readiness_is_the_ports_then_the_machine_s_own_healthcheck() {
    let spec = testing::spec(SPEC);
    let health = Health {
        test: HealthTest::Command(CommandLine::Shell("pg_isready || exit 1".into())),
        interval: 5,
        timeout: 3,
        retries: 3,
        start_period: 0,
    };
    assert_eq!(
        ready_test(&spec.machines["db"], Some(&health)),
        "/.isoloom-probe/busybox nc -z -w 2 127.0.0.1 5432 && ( pg_isready || exit 1 )"
    );
    assert_eq!(ready_test(&spec.machines["api"], Some(&health)), "( pg_isready || exit 1 )");
    assert_eq!(ready_test(&spec.machines["api"], None), "");
    assert_eq!(exec_runner("web"), "isoloom-exec-web.sh");
}

/// An image with neither `wget` nor `curl` (a bare Debian with Python added) still has its page
/// checked: through bash's `/dev/tcp`, passing on a 2xx and failing on a 5xx, as `wget` does.
#[cfg(unix)]
#[test]
fn a_page_is_checked_with_bash_where_the_image_has_no_wget_or_curl() {
    use std::io::{BufRead, BufReader, Write};

    use crate::container::image_ready_test;
    let Ok(bash) = std::fs::canonicalize("/bin/bash") else { return };
    // A PATH with bash alone: `wget` and `curl` aren't found, as in such an image.
    let tools = tempfile::tempdir().expect("a folder");
    std::os::unix::fs::symlink(&bash, tools.path().join("bash")).expect("bash linked");
    let checked = |status: &'static str| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("its port").port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("the check connects");
            // The whole request read, as a server does: one closed on unread bytes resets the
            // connection, and the answer may be lost.
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).expect("its request line");
            let mut header = String::new();
            while reader.read_line(&mut header).expect("a header") > 2 {
                header.clear();
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").expect("an answer");
            request
        });
        let health = Health {
            test: HealthTest::Http { port, path: "/healthz".into() },
            interval: 5,
            timeout: 3,
            retries: 3,
            start_period: 0,
        };
        let spec = testing::spec(SPEC);
        let line = image_ready_test(&spec.machines["api"], Some(&health));
        let passed = std::process::Command::new("/bin/sh")
            .args(["-c", &line])
            .env("PATH", tools.path())
            .status()
            .expect("sh runs")
            .success();
        (passed, server.join().expect("the server"))
    };
    assert_eq!(checked("200 OK"), (true, "GET /healthz HTTP/1.0\r\n".to_owned()));
    assert!(!checked("500 Internal Server Error").0, "a 5xx fails the check");
}

#[test]
fn a_machine_s_jobs_are_named_after_it_in_order() {
    let spec = testing::spec(SPEC);
    assert_eq!(init_names("web", &spec.machines["web"]), ["isoloom-init-web-1", "isoloom-init-web-2"]);
}

#[test]
fn only_a_project_file_with_an_owner_or_a_mode_goes_through_compose_s_environment() {
    let env = testing::env(SPEC, Target::Docker);
    let files = &env.machines["web"].files;
    assert_eq!(files.iter().map(copied_from_project).collect::<Vec<_>>(), [true, false, false]);
    assert_eq!(project_variables(&env), [(variable("web", 0), "conf/web.conf".to_owned())]);
    assert_eq!(variable("my-web", 2), "ISOLOOM_FILE_MY_WEB_2");
    assert_eq!(
        host_environment(&env),
        "ISOLOOM_FILE_WEB_0=\"$(cat 'conf/web.conf'; printf x)\" && ISOLOOM_FILE_WEB_0=\"${ISOLOOM_FILE_WEB_0%x}\" && export ISOLOOM_FILE_WEB_0 && "
    );
    // A VM places its files itself.
    assert_eq!(
        project_variables(&testing::env(&SPEC.replace("app: { image: nginx }", "os: debian@12"), Target::Vagrant)),
        []
    );
}

#[test]
fn every_helper_image_is_pinned_by_a_digest() {
    for image in [super::CHECK_IMAGE, super::PROBE_IMAGE, super::UTILITY_IMAGE] {
        let digest = image.split_once("@sha256:").map(|(_, d)| d).unwrap_or_default();
        assert!(digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()), "{image}");
    }
    // Alpine 3.20 is out of support: the utility image is a supported release.
    assert!(!super::UTILITY_IMAGE.starts_with("alpine:3.20"), "{}", super::UTILITY_IMAGE);
}
