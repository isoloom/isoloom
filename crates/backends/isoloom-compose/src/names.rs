//! The names of the services this backend adds beside the machines', each built in one place so
//! every file that names them tells them apart by the same rule.

pub(crate) use isoloom_render::container::check_runner as check_runner_service;

/// The service that stands in for the access machine while the checks run, so checks run from its
/// seat: the access machine is on demand (the `access` profile), so the checks can't count on it
/// running, and the stand-in, at its addresses, is never up beside it (only the `check` profile
/// starts it, and the checks' teardown takes it down).
pub(crate) const STAND_IN: &str = "isoloom-access";

/// The network sidecar of a machine (or of the [`STAND_IN`]), which sets its routes:
/// `isoloom-routes-<machine>`, under the prefix an environment's machines can't take, so no machine's name
/// is another's sidecar.
#[must_use]
pub(crate) fn routes_service(machine: &str) -> String {
    format!("isoloom-routes-{machine}")
}

/// The one-shot service that writes machine `machine`'s input files that have a default, and the
/// volume it writes them to: `isoloom-inputs-<machine>`, under the prefix an environment's
/// machines can't take.
#[must_use]
pub(crate) fn inputs_service(machine: &str) -> String {
    format!("isoloom-inputs-{machine}")
}

/// The service of a tool (`tools:`).
pub(crate) fn tool_service(tool: &str) -> String {
    format!("isoloom-tool-{tool}")
}

#[cfg(test)]
mod tests {
    use isoloom_plan::checks::Position;

    use super::*;

    #[test]
    fn the_runner_where_a_user_stands_has_the_short_name() {
        let user = Position::Machine("user".into());
        assert_eq!(check_runner_service(&user, &user), "isoloom-check");
        assert_eq!(check_runner_service(&Position::Networks, &user), "isoloom-check-isoloom-networks");
    }

    #[test]
    fn a_tools_service_is_named_after_it_under_isoloom() {
        assert_eq!(tool_service("shell"), "isoloom-tool-shell");
    }
}
