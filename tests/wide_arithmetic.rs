//! Independent native integer oracle for every vendored reciprocal width.
use strength_reduce::{
    StrengthReducedU8, StrengthReducedU16, StrengthReducedU32, StrengthReducedU64,
    StrengthReducedU128, StrengthReducedUsize,
};

fn main() {
    let mut cases = 0u64;
    for divisor in 1..=u8::MAX {
        let reduced = StrengthReducedU8::new(divisor);
        for numerator in u8::MIN..=u8::MAX {
            assert_eq!(numerator / reduced, numerator / divisor);
            assert_eq!(numerator % reduced, numerator % divisor);
            assert_eq!(
                StrengthReducedU8::div_rem(numerator, reduced),
                (numerator / divisor, numerator % divisor)
            );
            cases += 1;
        }
    }
    macro_rules! check {
        ($integer:ty, $reduced:ty, $truncate:expr) => {{
            let truncate = $truncate;
            let mut divisors = vec![1, 3, 7, <$integer>::MAX];
            for bit in 0..<$integer>::BITS {
                let power: $integer = 1 << bit;
                divisors.push(power);
                if power > 1 {
                    divisors.push(power - 1);
                }
                if power < <$integer>::MAX {
                    divisors.push(power + 1);
                }
            }
            let mut state: u128 = 0x64ad_31c8_91b2_f185;
            for _ in 0..256 {
                state = state
                    .wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
                    .wrapping_add(1);
                divisors.push(truncate(state).max(1));
            }
            divisors.sort_unstable();
            divisors.dedup();
            for divisor in divisors {
                let reduced = <$reduced>::new(divisor);
                for index in 0..2048 {
                    state = state
                        .wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
                        .wrapping_add(1);
                    let numerator = match index {
                        0 => 0,
                        1 => divisor - 1,
                        2 => divisor,
                        3 => divisor.saturating_add(1),
                        4 => <$integer>::MAX,
                        _ => truncate(state),
                    };
                    assert_eq!(numerator / reduced, numerator / divisor);
                    assert_eq!(numerator % reduced, numerator % divisor);
                    assert_eq!(
                        <$reduced>::div_rem(numerator, reduced),
                        (numerator / divisor, numerator % divisor)
                    );
                    cases += 1;
                }
            }
        }};
    }
    check!(u16, StrengthReducedU16, |state| state as u16);
    check!(u32, StrengthReducedU32, |state| state as u32);
    check!(u64, StrengthReducedU64, |state| state as u64);
    check!(u128, StrengthReducedU128, |state| state);
    check!(usize, StrengthReducedUsize, |state| state as usize);
    println!("PASS {cases} reciprocal quotient/remainder cases across all widths");
}
