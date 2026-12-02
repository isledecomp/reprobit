use super::describe;

#[test]
fn describes_each_instruction_with_the_facts_a_proposer_keys_on() {
    // mov al, [ebp+8]; mov ecx, [esp+4]; jne +0; ret
    let code = [0x8a, 0x45, 0x08, 0x8b, 0x4c, 0x24, 0x04, 0x75, 0x00, 0xc3];

    let described = describe(&code);

    assert_eq!(described.len(), 4);
    let load = &described[0];
    assert_eq!((load.offset, load.len), (0, 3));
    assert_eq!(load.mnemonic, "Mov");
    assert_eq!(load.registers, ["eax", "ebp"], "al is named as eax");
    assert_eq!(load.displacement, Some(8));
    assert_eq!(load.flow, "next");
    // `form` keeps a displacement off ebp and leaves out one off esp.
    assert!(load.form.contains("[8]"), "{}", load.form);
    assert_eq!(described[1].registers, ["ecx", "esp"]);
    assert_eq!(described[1].displacement, Some(4));
    assert!(!described[1].form.contains("[4]"), "{}", described[1].form);
    assert_eq!(described[2].flow, "conditional_branch");
    assert_eq!(described[3].flow, "return");
    assert_eq!(described[3].displacement, None);
}

#[test]
fn undecodable_bytes_come_out_invalid() {
    let described = describe(&[0x0f, 0xff]);

    assert_eq!(
        described.first().map(|one| one.mnemonic.as_str()),
        Some("Invalid")
    );
}
