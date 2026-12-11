include!(concat!(env!("OUT_DIR"), "/blocks_1_21_4.rs"));

#[inline]
pub fn is_solid(state_id: u32) -> bool {
    let idx = state_id as usize;
    SOLID_BITSET
        .get(idx >> 6)
        .is_some_and(|w| (w >> (idx & 63)) & 1 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn air_and_stone() {
        assert!(!is_solid(0));
        assert!(is_solid(1));
    }
}
