//! What both `downloads` and `media` use (docs/VERTICAL.md).

pub mod process;
#[cfg(test)]
pub mod testing;

/// Random bytes as hex, for ids and file names nobody can guess.
pub fn random_hex(bytes: usize) -> Option<String> {
    let mut random = vec![0; bytes];
    getrandom::fill(&mut random).ok()?;
    Some(random.iter().map(|byte| format!("{byte:02x}")).collect())
}
