use crate::Args;
use clap::{Command, CommandFactory};
use std::collections::BTreeSet;

fn features(command: &Command, path: &str, output: &mut BTreeSet<String>) {
    for argument in command.get_arguments() {
        if !matches!(argument.get_id().as_str(), "help" | "version")
            && (path.is_empty() || !argument.is_global_set())
        {
            let name = argument
                .get_long()
                .map_or_else(|| argument.get_id().to_string(), |name| format!("--{name}"));
            output.insert(format!("{path} {name}").trim().to_owned());
        }
    }
    for child in command
        .get_subcommands()
        .filter(|child| child.get_name() != "help")
    {
        let path = format!("{path} {}", child.get_name()).trim().to_owned();
        output.insert(path.clone());
        features(child, &path, output);
    }
}

#[test]
fn every_cli_command_and_argument_has_a_desktop_mapping() {
    let mut command = Args::command();
    command.build();
    let mut actual = BTreeSet::new();
    features(&command, "", &mut actual);
    let mapping = include_str!("../../../docs/CLI_GUI_PARITY.md");
    let mut registered = BTreeSet::new();
    for line in mapping.lines().filter(|line| line.starts_with("| `")) {
        let (keys, control) = line[2..].split_once(" | ").expect("mapping row");
        assert!(!control.trim_matches([' ', '|']).is_empty(), "{keys}");
        for key in keys.split(", ") {
            assert!(
                registered.insert(key.trim_matches('`').to_owned()),
                "duplicate: {key}"
            );
        }
    }
    assert_eq!(actual, registered);
}
