//! Seals what comes in, with the code in `ORE_FOUNDER_CODE`, and writes it out as Ore carries it:
//!
//! ```sh
//! ORE_FOUNDER_CODE=… cargo run -p ore-seal --example seal < client_secret.json
//! ```
//!
//! The code is taken without the spaces around it, as Ore takes what the person types.

use std::error::Error;
use std::io::read_to_string;

use ore_core::Secret;
use ore_seal::Sealed;

fn main() -> Result<(), Box<dyn Error>> {
    #[expect(clippy::disallowed_methods, reason = "a tool of the release's, with no window of Rune's")]
    let code = std::env::var("ORE_FOUNDER_CODE").map_err(|_| "set ORE_FOUNDER_CODE to the code to seal with")?;
    let (code, text) = (Secret::new(code.trim()), read_to_string(std::io::stdin())?);
    if code.is_empty() || text.trim().is_empty() {
        return Err("nothing to seal, or no code to seal it with".into());
    }
    println!("{}", Sealed::new(text.trim(), &code));
    Ok(())
}
