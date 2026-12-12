use ctutils::{Choice, CtAssign, CtEq, CtGt, CtLt, CtNeg, CtSelect};

fn main() {
    macro_rules! unsigned {
        ($($integer:ty),+) => {$(
            for a in [0, 1, 2, <$integer>::MAX / 2, <$integer>::MAX / 2 + 1, <$integer>::MAX] {
                for b in [0, 1, 2, <$integer>::MAX / 2, <$integer>::MAX / 2 + 1, <$integer>::MAX] {
                    assert_eq!(a.ct_eq(&b).to_bool(), a == b);
                    assert_eq!(a.ct_lt(&b).to_bool(), a < b);
                    assert_eq!(a.ct_gt(&b).to_bool(), a > b);
                    for (choice, selected) in [(Choice::FALSE, a), (Choice::TRUE, b)] {
                        assert_eq!(a.ct_select(&b, choice), selected);
                        let mut assigned = a;
                        assigned.ct_assign(&b, choice);
                        assert_eq!(assigned, selected);
                    }
                }
                assert_eq!(a.ct_neg(Choice::FALSE), a);
                assert_eq!(a.ct_neg(Choice::TRUE), a.wrapping_neg());
            }
        )+};
    }
    unsigned!(u8, u16, u32, u64, u128, usize);
    // Exercise nonzero predicates with caller range information, matching the
    // upstream hardening cases. This checks results on the executing target;
    // it does not establish constant-time code generation on other targets.
    macro_rules! nonzero {
        ($(($integer:ty, $constructor:ident)),+) => {$(
            let one: $integer = 1;
            for bit in 0..<$integer>::BITS {
                for value in [0, one, one << bit, <$integer>::MAX] {
                    for restricted in [value, value >> 1, value & (<$integer>::MAX >> 1)] {
                        assert_eq!(Choice::$constructor(restricted).to_bool(), restricted != 0);
                    }
                }
            }
        )+};
    }
    nonzero!(
        (u8, from_u8_nz),
        (u16, from_u16_nz),
        (u32, from_u32_nz),
        (u64, from_u64_nz),
        (u128, from_u128_nz)
    );
    for a in u8::MIN..=u8::MAX {
        assert_eq!(Choice::from_u8_nz(a).to_bool(), a != 0);
        for b in u8::MIN..=u8::MAX {
            assert_eq!(a.ct_lt(&b).to_bool(), a < b);
            assert_eq!(a.ct_gt(&b).to_bool(), a > b);
        }
    }
    macro_rules! signed {
        ($(($integer:ty, $nonzero:ty)),+) => {$(
            for a in [<$integer>::MIN, <$integer>::MIN + 1, -1, 0, 1, <$integer>::MAX] {
                for choice in [Choice::FALSE, Choice::TRUE] {
                    let expected = if choice.to_bool() { a.wrapping_neg() } else { a };
                    assert_eq!(a.ct_neg(choice), expected);
                    let mut assigned = a;
                    assigned.ct_neg_assign(choice);
                    assert_eq!(assigned, expected);
                    if let Some(nonzero) = <$nonzero>::new(a) {
                        assert_eq!(nonzero.ct_neg(choice).get(), expected);
                    }
                }
            }
        )+};
    }
    signed!(
        (i8, core::num::NonZeroI8),
        (i16, core::num::NonZeroI16),
        (i32, core::num::NonZeroI32),
        (i64, core::num::NonZeroI64),
        (i128, core::num::NonZeroI128),
        (isize, core::num::NonZeroIsize)
    );
    println!(
        "PASS upstream integer comparisons, nonzero predicates, selection and wrapping negation"
    );
}
