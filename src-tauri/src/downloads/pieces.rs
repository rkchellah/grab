//! Turns aria2's piece map into the 60 parts the screens draw.

const PARTS: u64 = 60;

/// A part is true only when every aria2 piece it touches has arrived.
/// `bitfield` is aria2's hex text, highest bit first.
pub fn parts(bitfield: &str, total: u64, piece_length: u64) -> Vec<bool> {
    let digits: Vec<u32> = bitfield.chars().filter_map(|c| c.to_digit(16)).collect();
    let has = |piece: u64| {
        let digit = usize::try_from(piece / 4).ok().and_then(|i| digits.get(i));
        digit.is_some_and(|digit| digit & (8 >> (piece % 4)) != 0)
    };
    let edge = |part: u64| {
        let byte = u128::from(total) * u128::from(part) / u128::from(PARTS);
        u64::try_from(byte).unwrap_or(total)
    };

    (0..PARTS)
        .map(|part| {
            if piece_length == 0 || total == 0 {
                return false;
            }
            // A file under 60 bytes has empty parts: use the byte they sit on.
            let first = edge(part) / piece_length;
            let end = edge(part + 1).div_ceil(piece_length).max(first + 1);
            (first..end).all(has)
        })
        .collect()
}

pub fn all(done: bool) -> Vec<bool> {
    vec![done; 60]
}

/// The 60 parts filled from the left, for a download that does not say which
/// of its parts have arrived.
pub fn filled(received: u64, total: u64) -> Vec<bool> {
    let whole = all(false).len() as u128;
    let reached = u128::from(received) * whole;
    (1..=whole)
        .map(|part| total > 0 && part * u128::from(total) <= reached)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn a_part_needs_every_piece_it_touches() {
        // 4 pieces, so each covers 15 parts. Pieces 0 and 1 have arrived.
        let found = parts("c", 4000, 1000);
        assert_eq!(found.len(), 60);
        assert!(found[..30].iter().all(|&done| done));
        assert!(found[30..].iter().all(|&done| !done));

        // 90 pieces into 60 parts: part 0 touches pieces 0 and 1.
        assert!(!parts("8", 90_000, 1000)[0]);
        assert!(parts("c", 90_000, 1000)[0]);
    }

    #[test]
    fn nothing_is_done_without_a_piece_map() {
        assert!(parts("", 4000, 1000).iter().all(|&done| !done));
        assert!(parts("f", 0, 1000).iter().all(|&done| !done));
    }
}
