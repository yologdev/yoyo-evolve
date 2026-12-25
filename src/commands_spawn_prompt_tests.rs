//! #1391: the `/spawn` child's system prompt carries the operator's
//! `--append-system-prompt[-file]` block last and exactly once, and is
//! byte-identical to the pre-#1391 prompt without the flag.

use super::spawn_child_system_prompt;

#[test]
fn without_the_flag_the_prompt_is_unchanged() {
    // The pre-#1391 shape, written out: `--system` text, blank line, context.
    assert_eq!(
        spawn_child_system_prompt(Some("Be brief"), "CTX".to_string(), None),
        "Be brief\n\nCTX"
    );
    assert_eq!(
        spawn_child_system_prompt(None, "CTX".to_string(), None),
        "CTX"
    );
}

#[test]
fn the_block_goes_last_and_once() {
    let block = crate::cli_config::appended_prompt_block(None, Some("do not push"))
        .expect("a non-blank value makes a block");
    let rows: &[(Option<&str>, String)] = &[
        (None, format!("CTX{block}")),
        (Some("Be brief"), format!("Be brief\n\nCTX{block}")),
    ];
    for (custom, want) in rows {
        let got = spawn_child_system_prompt(*custom, "CTX".to_string(), Some(&block));
        assert_eq!(&got, want, "custom={custom:?}");
        assert_eq!(got.matches("do not push").count(), 1);
        assert!(got.ends_with("do not push"));
    }
}
