//! `rbit-msvc-4x`, a `ReproBit` add-on for i386 COFF objects from MSVC 4.x.
//! Its rewrites change what a newer source cannot steer the old compiler
//! to: `schedule` reorders a function's instructions to a declared order
//! that keeps every dependence, `rename` renames registers in chosen
//! instructions where every value still reaches the same uses, `exchange`
//! swaps operands where the old compiler picked the other of two equal
//! forms, and `region` reorders and renames a straight run at once, proved
//! by simulating both runs.
//!
//! - `rbit-msvc-4x rewrite <object> schedule --symbol <name> --order <i,j,…>`
//! - `rbit-msvc-4x rewrite <object> rename --symbol <name> --map <i:from:to,…>`
//! - `rbit-msvc-4x rewrite <object> exchange --symbol <name> --at <i[:fields],…>`
//! - `rbit-msvc-4x rewrite <object> region --symbol <name> --rewrite <i,j,…[/i:from:to,…]>`
//! - `rbit-msvc-4x propose <built> <reference> <name>`
//! - `rbit-msvc-4x equivalent <built> <reference> <name>`

use std::io::Write as _;
use std::process::ExitCode;
use std::{env, fs};

use anyhow::{Context, Result, bail};
use reprobit_check::REWRITES;
use reprobit_common::addon::{EQUIVALENT, PROPOSE, REWRITE};

#[expect(
    clippy::print_stderr,
    reason = "the add-on protocol reads a failure's reason from stderr"
)]
fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rbit-msvc-4x: {error:#}");
            ExitCode::FAILURE
        }
    }
}

const USAGE: &str = "usage: rbit-msvc-4x rewrite <object> <rewrite>… | rbit-msvc-4x propose <built> <reference> <name> | rbit-msvc-4x equivalent <built> <reference> <name>, where each <rewrite> is ";

fn run(args: &[String]) -> Result<()> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [REWRITE, object, rewrites @ ..] if !rewrites.is_empty() && rewrites.len() % 5 == 0 => {
            let mut bytes = fs::read(object).with_context(|| format!("cannot read {object}"))?;
            for rewrite in rewrites.chunks(5) {
                reprobit_check::rewrite(&mut bytes, rewrite)?;
            }
            fs::write(object, bytes).with_context(|| format!("cannot write {object}"))
        }
        [PROPOSE, built, reference, symbol] => {
            let (built, reference) = (fs::read(built)?, fs::read(reference)?);
            let proposals = reprobit_check::propose(&built, &reference, symbol)?;
            writeln!(std::io::stdout(), "{}", serde_json::to_string(&proposals)?)?;
            Ok(())
        }
        [EQUIVALENT, built, reference, symbol] => {
            let built = fs::read(built).with_context(|| format!("cannot read {built}"))?;
            let reference =
                fs::read(reference).with_context(|| format!("cannot read {reference}"))?;
            // A refusal is the verdict, with its reason; only unreadable
            // input fails the command.
            let verdict = match reprobit_check::equivalent(&built, &reference, symbol)? {
                None => serde_json::json!({ "equivalent": true }),
                Some(reason) => serde_json::json!({ "equivalent": false, "reason": reason }),
            };
            writeln!(std::io::stdout(), "{verdict}")?;
            Ok(())
        }
        _ => bail!("{USAGE}{REWRITES}"),
    }
}
