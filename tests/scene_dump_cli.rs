use std::process::Command;

fn digdug(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_digdug")).args(args).output().unwrap()
}

#[test]
fn invalid_arguments_fail_before_loading_arcade_data() {
    for (args, expected) in [
        (&["--dump-scene", "0"][..], "frame count"),
        (&["--dump-scene", "5", "--bogus"], "unknown option"),
        (&["--dump-scene", "5", "--window-size", "1x1"], "--window-size"),
        (&["--window-size", "wide"], "--window-size"),
    ] {
        let output = digdug(args);
        assert_eq!(output.status.code(), Some(64), "{args:?}");
        assert!(String::from_utf8(output.stderr).unwrap().contains(expected), "{args:?}");
    }
}

#[test]
#[ignore = "requires user-supplied Dig Dug Rev 2 ROMs; run with --include-ignored"]
fn dump_prints_only_json_for_round_one() {
    let output = digdug(&["--dump-scene", "720"]);
    assert!(output.status.success());
    let json = String::from_utf8(output.stdout).unwrap();
    assert!(json.starts_with('{') && json.ends_with("}\n"));
    for part in [
        r#""in_game": true"#,
        r#""player": {"x": 97, "y": 144, "facing": "right""#,
        r#""kind": "fygar", "state": "walking""#,
    ] {
        assert!(json.contains(part), "missing {part}\n{json}");
    }
}
