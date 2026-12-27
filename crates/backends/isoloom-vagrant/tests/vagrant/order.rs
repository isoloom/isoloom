//! The VMs' start order as the Vagrantfile keeps it (`vagrant_boot.rb`): one after the other on
//! every provider but libvirt, at once on libvirt with each VM waiting for the VMs it starts after.

use std::path::Path;

use isoloom_test_support::needs;

use crate::testing::{Outcome, VAGRANT_STAND_IN_RB, loadable, printed};

/// Before Vagrant's stand-in ([`VAGRANT_STAND_IN_RB`], which loads `ARGV[0]`): the command's
/// arguments, `ISOLOOM_ARGV` (one a line), after the Vagrantfile's path, and no
/// `VAGRANT_NO_PARALLEL` from the test's environment.
const BEFORE_RB: &str = r#"
ARGV.replace([ARGV.first] + ENV.fetch("ISOLOOM_ARGV").split("\n"))
ENV.delete("VAGRANT_NO_PARALLEL")
"#;

/// Once the Vagrantfile is loaded: whether the machines come up at once and the ones the
/// command brings up. With `ISOLOOM_RUN`, runs each of them on its own thread as Vagrant's
/// parallel batch does (the last one first), each through `IsoloomBoot.up` as the Vagrantfile's
/// `IsoloomBoot::Wait` runs it, the one named by `ISOLOOM_FAIL` failing, the one named by
/// `ISOLOOM_NESTED_FAIL` fetching its box through an `up` of its own that fails and is rescued
/// (as Vagrant rescues a box another machine added first), and prints what happened, in order.
const AFTER_RB: &str = r#"
puts "at once: #{!ENV.key?("VAGRANT_NO_PARALLEL")}"
puts "batch: #{IsoloomBoot.batch.join(" ")}"
exit unless ENV["ISOLOOM_RUN"]
log = Queue.new
threads = IsoloomBoot.batch.reverse.map do |machine|
  Thread.new do
    begin
      IsoloomBoot.up(machine, true) do
        log << "start #{machine}"
        if machine == ENV["ISOLOOM_NESTED_FAIL"]
          begin
            IsoloomBoot.up(machine, true) { sleep 0.02; raise ArgumentError, "the box already exists" }
          rescue ArgumentError
            log << "box fetched by another #{machine}"
          end
        end
        sleep 0.02
        raise "it failed" if machine == ENV["ISOLOOM_FAIL"]
        log << "up #{machine}"
      end
    rescue IsoloomBoot::Failed => e
      log << "stopped #{machine}: #{e.message}"
    rescue RuntimeError
      log << "failed #{machine}"
    end
  end
end
threads.each(&:join)
puts Array.new(log.size) { log.pop }
"#;

/// What the Vagrantfile, loaded between [`BEFORE_RB`] and [`AFTER_RB`], prints for `example`'s Vagrantfile, written under `dir`, run as `vagrant
/// <argv>` with `env` set.
fn run(example: &str, dir: &Path, argv: &[&str], env: &[(&str, &str)]) -> Outcome<Vec<String>> {
    let (vagrantfile, mut ruby) = loadable(example, dir)?;
    ruby.arg("-e").arg(format!("{BEFORE_RB}{VAGRANT_STAND_IN_RB}{AFTER_RB}")).arg(&vagrantfile);
    ruby.env("ISOLOOM_ARGV", argv.join("\n"));
    for var in ["VAGRANT_DEFAULT_PROVIDER", "ISOLOOM_RUN", "ISOLOOM_FAIL"] {
        ruby.env_remove(var);
    }
    for (k, v) in env {
        ruby.env(k, v);
    }
    Ok(printed(ruby)?.lines().map(str::to_owned).collect())
}

/// The line of `lines` that is `line`'s position, or a report naming it.
fn at(lines: &[String], line: &str) -> Outcome<usize> {
    lines.iter().position(|l| l == line).ok_or_else(|| format!("no `{line}` in {lines:?}").into())
}

/// A `vagrant` command's arguments, the variables it is run with, and whether its machines come up
/// at once.
type Case<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)], bool);

/// Machines come up at once only when the command's provider is libvirt: given with `--provider`
/// (either form), else Vagrant's default (`VAGRANT_DEFAULT_PROVIDER`); any other or none, one
/// after the other.
#[test]
#[ignore = "needs ruby: runs the Vagrantfile's Ruby here, as Vagrant's own Ruby would; `cargo xtask test` runs it"]
fn machines_come_up_at_once_on_libvirt_only() -> Outcome {
    needs(&["ruby"])?;
    let scratch = tempfile::Builder::new().prefix("isoloom-order-").tempdir()?;
    let cases: [Case; 6] = [
        (&["up", "--provider", "libvirt"], &[], true),
        (&["up", "--provider=libvirt"], &[], true),
        (&["up"], &[("VAGRANT_DEFAULT_PROVIDER", "libvirt")], true),
        (&["up", "--provider", "virtualbox"], &[("VAGRANT_DEFAULT_PROVIDER", "libvirt")], false),
        (&["up", "--provider=qemu"], &[], false),
        (&["up"], &[], false),
    ];
    for (i, (argv, env, at_once)) in cases.into_iter().enumerate() {
        let out = run("segmented", &scratch.path().join(i.to_string()), argv, env)?;
        assert_eq!(out[0], format!("at once: {at_once}"), "vagrant {argv:?} with {env:?}");
    }
    Ok(())
}

/// A `vagrant up` brings up the machines it names (a `/regexp/` as Vagrant reads one), else every
/// machine but the access one, whatever options come between.
#[test]
#[ignore = "needs ruby: runs the Vagrantfile's Ruby here, as Vagrant's own Ruby would; `cargo xtask test` runs it"]
fn the_machines_a_vagrant_up_brings_up_are_the_ones_it_names_else_all_but_the_access_machine() -> Outcome {
    needs(&["ruby"])?;
    let scratch = tempfile::Builder::new().prefix("isoloom-order-").tempdir()?;
    let cases: [(&[&str], &str); 4] = [
        (&["up", "--provider", "libvirt"], "batch: isoloom-router cache web"),
        (&["up", "--provider", "libvirt", "--provision-with", "ready", "user"], "batch: user"),
        (&["--debug", "up", "cache", "--no-provision", "web"], "batch: cache web"),
        (&["up", "/^c/"], "batch: cache"),
    ];
    for (i, (argv, batch)) in cases.into_iter().enumerate() {
        let out = run("segmented", &scratch.path().join(i.to_string()), argv, &[])?;
        assert_eq!(out[1], batch, "vagrant {argv:?}");
    }
    Ok(())
}

/// On libvirt, every machine starts once the machines it starts after are up: the router first,
/// the web server after its cache, the controller last; a machine not in the command isn't
/// waited for.
#[test]
#[ignore = "needs ruby: runs the Vagrantfile's Ruby here, as Vagrant's own Ruby would; `cargo xtask test` runs it"]
fn at_once_each_machine_starts_after_the_ones_it_starts_after() -> Outcome {
    needs(&["ruby"])?;
    let scratch = tempfile::Builder::new().prefix("isoloom-order-").tempdir()?;
    let cases = [
        ("segmented", vec![("cache", vec!["isoloom-router"]), ("web", vec!["isoloom-router", "cache"])]),
        (
            "supplier-portal-api",
            vec![("web", vec!["database"]), ("isoloom-controller", vec!["database", "web"])],
        ),
    ];
    for (example, after) in cases {
        let out = run(
            example,
            &scratch.path().join(example),
            &["up", "--provider", "libvirt"],
            &[("ISOLOOM_RUN", "1")],
        )?;
        for (machine, first) in after {
            let start = at(&out, &format!("start {machine}"))?;
            for other in first {
                assert!(
                    at(&out, &format!("up {other}"))? < start,
                    "{example}: {machine} started before {other} was up: {out:?}"
                );
            }
        }
    }
    // Named alone, the web server waits for nothing: its cache isn't in the command.
    let alone = run(
        "segmented",
        &scratch.path().join("alone"),
        &["up", "--provider", "libvirt", "web"],
        &[("ISOLOOM_RUN", "1")],
    )?;
    assert_eq!(alone[2..], ["start web", "up web"]);
    Ok(())
}

/// A machine whose `vagrant up` fails stops the machines that start after it, each naming it,
/// instead of leaving them waiting; the others still come up.
#[test]
#[ignore = "needs ruby: runs the Vagrantfile's Ruby here, as Vagrant's own Ruby would; `cargo xtask test` runs it"]
fn a_failed_machine_stops_the_ones_waiting_for_it() -> Outcome {
    needs(&["ruby"])?;
    let scratch = tempfile::Builder::new().prefix("isoloom-order-").tempdir()?;
    let out = run(
        "segmented",
        scratch.path(),
        &["up", "--provider", "libvirt"],
        &[("ISOLOOM_RUN", "1"), ("ISOLOOM_FAIL", "cache")],
    )?;
    at(&out, "failed cache")?;
    at(&out, "stopped web: web starts after cache, whose `vagrant up` failed: web wasn't started")?;
    at(&out, "up isoloom-router")?;
    Ok(())
}

/// A machine whose box another machine is fetching at the same moment: Vagrant's own fetch fails
/// inside its `up` ("already exists") and is rescued, the machine coming up on the other's box.
/// The machines waiting for it start once it is up, instead of taking that inner failure for its.
#[test]
#[ignore = "needs ruby: runs the Vagrantfile's Ruby here, as Vagrant's own Ruby would; `cargo xtask test` runs it"]
fn a_box_another_machine_fetched_first_doesnt_stop_the_ones_waiting() -> Outcome {
    needs(&["ruby"])?;
    let scratch = tempfile::Builder::new().prefix("isoloom-order-").tempdir()?;
    let out = run(
        "segmented",
        scratch.path(),
        &["up", "--provider", "libvirt"],
        &[("ISOLOOM_RUN", "1"), ("ISOLOOM_NESTED_FAIL", "cache")],
    )?;
    let fetched = at(&out, "box fetched by another cache")?;
    let cache = at(&out, "up cache")?;
    let web = at(&out, "start web")?;
    assert!(fetched < cache && cache < web, "{out:#?}");
    assert!(!out.iter().any(|l| l.starts_with("stopped")), "{out:#?}");
    Ok(())
}
