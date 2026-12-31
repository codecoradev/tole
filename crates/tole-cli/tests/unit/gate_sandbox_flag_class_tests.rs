use super::{sandbox_flag_class, Cli};
use clap::Parser;

fn class(args: &[&str]) -> (bool, bool) {
    let mut argv = vec!["tole"];
    argv.extend_from_slice(args);
    sandbox_flag_class(&Cli::try_parse_from(argv).unwrap().command)
}

#[test]
fn ordinary_commands_are_attended_and_start_servers() {
    assert_eq!(class(&["doctor"]), (false, false));
    assert_eq!(class(&["run", "hello"]), (false, false));
}

#[test]
fn sandbox_and_plugin_start_no_session_server() {
    assert_eq!(class(&["sandbox", "list"]), (false, true));
    #[cfg(feature = "mcp")]
    assert_eq!(class(&["plugin", "list"]), (false, true));
}

#[cfg(feature = "shell-tools")]
#[test]
fn serve_and_acp_are_unattended() {
    assert_eq!(class(&["serve"]), (true, false));
    assert_eq!(class(&["acp"]), (true, false));
}

#[cfg(all(feature = "mcp", feature = "shell-tools"))]
#[test]
fn the_mcp_face_is_unattended() {
    assert_eq!(class(&["mcp"]), (true, false));
}

#[cfg(feature = "shell-tools")]
#[test]
fn cron_and_hook_start_no_server() {
    assert_eq!(class(&["cron", "tick"]), (false, true));
    assert_eq!(class(&["hook", "list"]), (false, true));
}
