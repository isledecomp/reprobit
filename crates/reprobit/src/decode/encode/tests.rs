use super::super::{Isa, Mips, facts};
use super::encode;

const MIPS: Isa = Isa::Mips {
    cpu: Mips::Cpu,
    big: true,
};

#[test]
fn mips_addiu_takes_other_registers_and_immediate() {
    // `addiu v0,a0,1` and `addiu v1,a0,2`, from GNU as -EB read back by objdump.
    let other = facts(MIPS, &0x2483_0002_u32.to_be_bytes()).expect("one instruction");

    let encoded = encode(
        MIPS,
        &0x2482_0001_u32.to_be_bytes(),
        &other.registers,
        other.immediate,
    )
    .expect("an encoding exists");

    assert_eq!(encoded, 0x2483_0002_u32.to_be_bytes());
}

#[test]
fn wrong_register_count_is_refused() {
    let error = encode(MIPS, &0x2482_0001_u32.to_be_bytes(), &[1], Some(1))
        .expect_err("addiu names two registers");

    assert!(error.to_string().contains("2 registers"), "{error}");
}

#[test]
fn mips_immediate_wider_than_field_is_refused() {
    let base = facts(MIPS, &0x2482_0001_u32.to_be_bytes()).expect("one instruction");

    let error = encode(
        MIPS,
        &0x2482_0001_u32.to_be_bytes(),
        &base.registers,
        Some(0x1_0000),
    )
    .expect_err("addiu holds 16 bits");

    assert!(error.to_string().contains("immediate"), "{error}");
}
