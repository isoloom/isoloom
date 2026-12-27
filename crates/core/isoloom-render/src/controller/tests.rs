//! The retry helpers, driven by a POSIX `sh` (they run on the Linux controller) with a fake
//! `ansible-playbook` that prints what Ansible prints: `fatal:` lines and a PLAY RECAP. The
//! retry's cases are here too: unreachable hosts alone run again on their own, a failed task
//! beside an unreachable host isn't retried, nor is a playbook that doesn't parse, and the runs
//! stop after four.

// The helpers run on the Linux controller: their tests run where `sh` is the host's.
#![cfg(unix)]

use isoloom_spec::shell::quote;

use super::{ATTEMPTS, RETRY_DIR, TRANSIENT, helpers, provision_script};

/// One run of the fake: what it prints and its exit code.
struct Run {
    out: String,
    code: i32,
}

/// A host's line in the recap: its name, unreachable count, failed count.
type Host<'a> = (&'a str, u32, u32);

/// A recap line per host.
fn recap(hosts: &[Host]) -> String {
    let lines: String = hosts
        .iter()
        .map(|(h, u, f)| format!("{h:<27}: ok=3    changed=1    unreachable={u}    failed={f}    skipped=0    rescued=0    ignored=0\n"))
        .collect::<Vec<_>>()
        .concat();
    format!("\nPLAY RECAP *********************************************************************\n{lines}")
}

/// A `fatal:` line for `host` with `msg`, as the default callback writes it.
fn fatal(host: &str, msg: &str) -> String {
    format!("fatal: [{host}]: FAILED! => {{\"changed\": false, \"msg\": \"{msg}\"}}\n")
}

/// An `UNREACHABLE!` line for `host`.
fn gone(host: &str) -> String {
    format!("fatal: [{host}]: UNREACHABLE! => {{\"msg\": \"ntlm: the specified credentials were rejected by the server\", \"unreachable\": true}}\n")
}

fn run(lines: &[String], hosts: &[Host], code: i32) -> Run {
    Run {
        out: format!("PLAY [all] ***\n{}{}", lines.concat(), recap(hosts)),
        code,
    }
}

fn ok() -> Run {
    run(&[], &[("web", 0, 0), ("dc01", 0, 0)], 0)
}

fn unreachable() -> Run {
    run(&[gone("dc01")], &[("web", 0, 0), ("dc01", 1, 0)], 4)
}

struct Outcome {
    code: i32,
    out: String,
    /// The fake's arguments, one line per run, the folder written `$DIR`.
    calls: Vec<String>,
    /// The hosts in the limit file, as each retry saw them.
    limits: Vec<String>,
    /// The folder the run wrote in, removed when the outcome goes.
    dir: tempfile::TempDir,
}

/// Runs `run_play fake -i inv site.yml` under `sh -e` with no pauses; the fake answers each run
/// with the next of `runs` (then succeeds).
fn play(runs: &[Run]) -> Outcome {
    let scratch = tempfile::Builder::new().prefix("isoloom-playbooks-").tempdir().unwrap();
    let dir = scratch.path();
    let cases: String = runs
        .iter()
        .enumerate()
        .map(|(i, r)| format!("    {}) printf '%s' {}; return {};;\n", i + 1, quote(&r.out), r.code))
        .collect::<Vec<_>>()
        .concat();
    let body = format!(
        "set -e\nD={d}\n{helpers}fake() {{\n  echo \"$*\" >> \"$D/calls\"\n  case \"$*\" in *--limit*) echo $(cat \"$D/site.retry\") >> \"$D/limits\";; esac\n  case $(wc -l < \"$D/calls\" | tr -d ' ') in\n{cases}    *) return 0;;\n  esac\n}}\nrun_play fake -i inv site.yml\necho after\n",
        d = dir.display(),
        helpers = helpers(),
    );
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(&body)
        .env("ISOLOOM_RETRY_PAUSE", "0")
        .env("ANSIBLE_RETRY_FILES_SAVE_PATH", dir)
        .output()
        .unwrap();
    let lines = |f: &str| -> Vec<String> {
        std::fs::read_to_string(dir.join(f))
            .unwrap_or_default()
            .lines()
            .map(|l| l.replace(&dir.display().to_string(), "$DIR"))
            .collect()
    };
    Outcome {
        code: out.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&out.stdout).into_owned(),
        calls: lines("calls"),
        limits: lines("limits"),
        dir: scratch,
    }
}

const FIRST: &str = "-i inv site.yml";
const AGAIN: &str = "-i inv site.yml --limit @$DIR/site.retry";

#[test]
fn unreachable_hosts_alone_are_run_again_on_their_own_after_a_pause() {
    // dc01 and srv02 drop WinRM after a reboot; the next run reaches dc01, the third srv02.
    let both = run(&[gone("dc01"), gone("srv02")], &[("web", 0, 0), ("dc01", 1, 0), ("srv02", 1, 0)], 4);
    let one = run(&[gone("srv02")], &[("dc01", 0, 0), ("srv02", 1, 0)], 4);
    let o = play(&[both, one, ok()]);
    assert_eq!(o.code, 0, "{}", o.out);
    assert_eq!(o.calls, [FIRST, AGAIN, AGAIN]);
    assert_eq!(o.limits, ["dc01 srv02", "srv02"]);
    assert!(
        o.out
            .contains("isoloom: site.yml: unreachable: dc01 srv02; waiting 0 s, then running it again on them (2/4)"),
        "{}",
        o.out
    );
    assert!(
        o.out
            .contains("isoloom: site.yml: unreachable: srv02; waiting 0 s, then running it again on them (3/4)"),
        "{}",
        o.out
    );
    assert!(o.out.trim_end().ends_with("after"), "{}", o.out);
}

#[test]
fn hosts_that_stay_unreachable_stop_the_setup_after_four_runs() {
    let o = play(&[unreachable(), unreachable(), unreachable(), unreachable(), ok()]);
    assert_eq!(o.code, 4, "{}", o.out);
    assert_eq!(o.calls.len(), usize::try_from(ATTEMPTS).unwrap());
    assert!(
        o.out.contains("isoloom: site.yml: still unreachable after 4 runs: dc01; giving up"),
        "{}",
        o.out
    );
    assert!(!o.out.contains("after\n"), "set -e stops the setup: {}", o.out);
}

#[test]
fn a_failed_task_is_not_retried_even_with_a_host_unreachable() {
    // ansible-playbook exits 4 when a host is unreachable even if a task failed on another: the
    // recap's `failed=1` says the failure is real.
    let mixed = run(&[gone("dc01"), fatal("web", "no such user")], &[("dc01", 1, 0), ("web", 0, 1)], 4);
    let o = play(&[mixed, ok()]);
    assert_eq!((o.code, o.calls.len()), (4, 1), "{}", o.out);
    assert!(o.out.contains("isoloom: site.yml: a task failed on web: not retried"), "{}", o.out);
    assert!(!o.out.contains("running it again"), "{}", o.out);
    // A task that failed on its own (exit 2) isn't either.
    let own = play(&[run(&[fatal("dc01", "no such user")], &[("web", 0, 0), ("dc01", 0, 1)], 2), ok()]);
    assert_eq!((own.code, own.calls.len()), (2, 1), "{}", own.out);
    assert!(!own.out.contains("after"));
}

#[test]
fn a_playbook_that_does_not_parse_is_not_retried() {
    // ansible-core exits 4 for a syntax error too: no recap.
    let syntax = Run {
        out: "ERROR! We were unable to read either as JSON nor YAML\n".into(),
        code: 4,
    };
    let o = play(&[syntax, ok()]);
    assert_eq!((o.code, o.calls.len()), (4, 1), "{}", o.out);
    assert!(o.out.contains("with no unreachable host or dropped connection: not retried"), "{}", o.out);
    assert!(!o.out.contains("running it again") && !o.out.contains("after"), "{}", o.out);
}

/// A message of each kind the list knows, as Ansible and pywinrm word it.
const TRANSIENT_MESSAGES: &[&str] = &[
    "winrm send_input failed; \\nstdout: \\nstderr ",
    "The pipe has been ended.",
    "WinRMTransportError: (u'http', u'Bad HTTP response returned from server. Code 500')",
    "WinRMOperationTimeoutError",
    "HTTPSConnectionPool(host='10.0.0.5', port=5986): Read timeout. (read timeout=30)",
    "kerberos: Bad HTTP response returned from server. Code 500",
    "ntlm: the server answered 500 while the host restarted",
    "('Connection aborted.', RemoteDisconnected('Remote end closed connection without response'))",
    "[Errno 104] Connection reset by peer",
    "[Errno 111] Connection refused",
    "ssh: connect to host 10.0.0.5 port 22: Connection timed out",
    "Failed to connect to the host via ssh: kex_exchange_identification",
    "Shared connection to 10.0.0.5 closed.",
    "write: Broken pipe",
];

#[test]
fn a_task_cut_by_a_dropped_connection_runs_again_on_its_host_whatever_the_message() {
    for msg in TRANSIENT_MESSAGES {
        let cut = run(&[fatal("dc01", msg)], &[("web", 0, 0), ("dc01", 0, 1)], 2);
        let o = play(&[cut, ok()]);
        assert_eq!((o.code, o.calls.len()), (0, 2), "{msg}: {}", o.out);
        assert_eq!(o.limits, ["dc01"], "{msg}");
        assert!(
            o.out
                .contains("the play was cut by a dropped connection on dc01; waiting 0 s, then running it again on them (2/4)"),
            "{msg}: {}",
            o.out
        );
    }
}

#[test]
fn a_play_cut_twice_finishes_on_the_third_run() {
    let cut = || run(&[fatal("dc01", "winrm send_input failed")], &[("web", 0, 0), ("dc01", 0, 1)], 2);
    let o = play(&[cut(), cut(), ok()]);
    assert_eq!(o.code, 0, "{}", o.out);
    assert_eq!(o.calls, [FIRST, AGAIN, AGAIN]);
    assert!(o.out.contains("(3/4)") && o.out.trim_end().ends_with("after"), "{}", o.out);
}

#[test]
fn a_host_with_a_real_failure_beside_a_dropped_connection_is_not_retried() {
    // The same host: one task cut by WinRM (in a loop), another failing on its own.
    let both = run(
        &[fatal("dc01", "winrm send_input failed"), fatal("dc01", "no such user")],
        &[("web", 0, 0), ("dc01", 0, 1)],
        2,
    );
    let o = play(&[both, ok()]);
    assert_eq!((o.code, o.calls.len()), (2, 1), "{}", o.out);
}

#[test]
fn mixed_hosts_retry_only_the_cut_and_unreachable_ones() {
    // web got through; dc01's task was cut, dc02 unreachable: only those two run again.
    let mixed = run(
        &[fatal("dc01", "The pipe has been ended."), gone("dc02")],
        &[("web", 0, 0), ("dc01", 0, 1), ("dc02", 1, 0)],
        4,
    );
    let o = play(&[mixed, ok()]);
    assert_eq!((o.code, o.calls.clone()), (0, vec![FIRST.to_owned(), AGAIN.to_owned()]), "{}", o.out);
    assert_eq!(o.limits, ["dc02 dc01"]);
    assert!(o.out.contains("unreachable: dc02 dc01; waiting 0 s"), "{}", o.out);
    // And a real failure anywhere stops it at once, whatever else was cut.
    let real = run(
        &[fatal("web", "no such user"), fatal("dc01", "The pipe has been ended.")],
        &[("web", 0, 1), ("dc01", 0, 1)],
        2,
    );
    let o2 = play(&[real, ok()]);
    assert_eq!((o2.code, o2.calls.len()), (2, 1), "{}", o2.out);
    assert!(o2.out.contains("a task failed on web: not retried"), "{}", o2.out);
}

#[test]
fn an_ignored_failure_doesnt_count() {
    let ignored = run(
        &[fatal("dc01", "no such user"), "...ignoring\n".into(), fatal("dc01", "Connection reset by peer")],
        &[("web", 0, 0), ("dc01", 0, 1)],
        2,
    );
    let o = play(&[ignored, ok()]);
    assert_eq!((o.code, o.calls.len()), (0, 2), "{}", o.out);
}

#[test]
fn the_output_is_read_through_colors_and_delegation() {
    let colored = Run {
        out: "\u{1b}[0;31mfatal: [dc01 -> localhost]: FAILED! => {\"msg\": \"Connection refused\"}\u{1b}[0m\nPLAY RECAP ***\n\u{1b}[0;31mdc01\u{1b}[0m : \u{1b}[0;32mok=2\u{1b}[0m changed=0 unreachable=0 \u{1b}[0;31mfailed=1\u{1b}[0m skipped=0\n"
            .into(),
        code: 2,
    };
    let o = play(&[colored, ok()]);
    assert_eq!((o.code, o.calls.len()), (0, 2), "{}", o.out);
    assert_eq!(o.limits, ["dc01"]);
}

#[test]
fn the_retry_file_is_removed_once_the_play_succeeds() {
    let o = play(&[unreachable(), ok()]);
    assert_eq!(o.code, 0, "{}", o.out);
    assert!(!o.dir.path().join("site.retry").exists());
}

#[test]
fn the_transient_list_fits_in_its_single_quotes() {
    isoloom_test_support::assert_every!(TRANSIENT.iter(), |t: &&&str| !t.contains('\'') && **t == t.to_lowercase());
    assert!(helpers().lines().any(|l| l == format!("_isoloom_attempts={ATTEMPTS}")), "{}", helpers());
}

#[test]
fn a_failed_download_is_tried_again() {
    let run = |body: &str| {
        let s = format!(
            "set -e\n{}n=0\nget() {{ n=$((n + 1)); {body}; }}\nretry_download get\necho \"calls=$n\"\n",
            helpers()
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&s)
            .env("ISOLOOM_RETRY_PAUSE", "0")
            .output()
            .unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let (second_try, out) = run("[ $n -ge 2 ]");
    assert_eq!(second_try, Some(0), "{out}");
    assert!(out.ends_with("calls=2\n"), "{out}");
    let (never, _) = run("return 1");
    assert_eq!(never, Some(1));
}

#[test]
fn the_script_runs_each_playbook_through_run_play_with_retry_files_on() {
    let source = isoloom_spec::parse(
        "version: 1\nname: p\nnetworks:\n  lab: { cidr: 10.9.0.0/24 }\nmachines:\n  web:\n    networks: { lab: 10 }\n    os: debian@12\nprovision:\n  - ansible: ansible/site.yml\n    vars: { greeting: hi there }\n",
    )
    .unwrap();
    let spec = isoloom_plan::Lab::new(source).spec();
    let s = provision_script(&spec, &["web".into()]);
    // Retry files on, then the helpers, then each playbook from its folder through `run_play`.
    let (head, plays) = s.split_once(&helpers()).expect("the helpers");
    assert!(
        head.ends_with(&format!(
            "\nmkdir -p {RETRY_DIR}\nexport ANSIBLE_RETRY_FILES_ENABLED=True ANSIBLE_RETRY_FILES_SAVE_PATH={RETRY_DIR}\n"
        )),
        "{head}"
    );
    assert_eq!(
        plays,
        "cd '/opt/isoloom/ansible'\n[ ! -f requirements.yml ] || install_requirements requirements.yml\nrun_play ansible-playbook -i /etc/isoloom/inventory.ini -e '{\"greeting\":\"hi there\"}' --limit 'web' 'site.yml'\n"
    );
}

#[test]
fn every_machine_its_roles_and_its_inventories_unless_limited() {
    let source = isoloom_spec::parse(
        "version: 1\nname: p\nnetworks:\n  lab: { cidr: 10.9.0.0/24 }\nmachines:\n  web:\n    networks: { lab: 10 }\n    os: debian@12\nprovision:\n  - ansible: site.yml\n    requirements: roles/requirements.yml\n    inventory: [extra.ini, more.ini]\n",
    )
    .unwrap();
    let spec = isoloom_plan::Lab::new(source).spec();
    let s = provision_script(&spec, &[]);
    assert!(
        s.ends_with("cd '/opt/isoloom/.'\ninstall_requirements '/opt/isoloom/roles/requirements.yml'\nrun_play ansible-playbook -i /etc/isoloom/inventory.ini -i '/opt/isoloom/extra.ini' -i '/opt/isoloom/more.ini' 'site.yml'\n"),
        "{s}"
    );
    assert!(
        provision_script(&spec, &["a".into(), "b".into()]).ends_with(
            "\nrun_play ansible-playbook -i /etc/isoloom/inventory.ini -i '/opt/isoloom/extra.ini' -i '/opt/isoloom/more.ini' --limit 'a,b' 'site.yml'\n"
        ),
        "limited to the machines given"
    );
}

#[cfg(unix)]
#[test]
fn galaxy_down_the_collections_come_from_their_github_tags() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (bin, repo, log) = (dir.path().join("bin"), dir.path().join("fixture/repo-1"), dir.path().join("log"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("galaxy.yml"), "namespace: ansible\n").unwrap();
    let stub = |name: &str, body: &str| {
        let p = bin.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // Galaxy is down: `install` fails; a collection builds into the folder it is given.
    stub(
        "ansible-galaxy",
        r#"echo "ansible-galaxy $*" >> "$LOG"
case "$1 $2" in
  "install -r") exit 1 ;;
  "collection build") touch "$5/built.tar.gz" ;;
esac
exit 0"#,
    );
    // Ansible's Python reads the requirements: one collection pinned, one not (its latest
    // release then), one not, of a repository without releases (its default branch).
    stub(
        "python3",
        "printf 'collection ansible.windows 2.5.0\\ncollection ansible.posix \\ncollection my.own \\n'",
    );
    stub(
        "curl",
        r#"echo "curl $*" >> "$LOG"
case "$*" in
  *ansible.posix/releases/latest*) echo https://github.com/ansible-collections/ansible.posix/releases/tag/2.2.2 ;;
  *releases/latest*) echo https://github.com/ansible-collections/my.own/releases ;;
  *) tar -czf - -C "$FIXTURE" . ;;
esac"#,
    );
    let script = format!("set -e\n{}install_requirements requirements.yml\n", helpers());
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(&script)
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
        .env("ISOLOOM_RETRY_PAUSE", "0")
        .env("LOG", &log)
        .env("FIXTURE", dir.path().join("fixture"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{said}");
    let log = std::fs::read_to_string(&log).unwrap();
    assert_eq!(log.matches("ansible-galaxy install -r requirements.yml").count(), 5, "{log}");
    for wanted in [
        "curl -fsSL --retry 2 https://github.com/ansible-collections/ansible.windows/archive/refs/tags/2.5.0.tar.gz",
        "curl -fsSL --retry 2 https://github.com/ansible-collections/ansible.posix/archive/refs/tags/2.2.2.tar.gz",
        "curl -fsSL --retry 2 https://github.com/ansible-collections/my.own/archive/HEAD.tar.gz",
    ] {
        assert!(log.contains(wanted), "{wanted}\n{log}");
    }
    assert_eq!(log.matches("ansible-galaxy collection install --no-deps").count(), 3, "{log}");
    assert!(
        said.contains("Ansible Galaxy failed: installing requirements.yml from GitHub instead"),
        "{said}"
    );
}
