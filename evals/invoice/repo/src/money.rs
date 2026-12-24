/// `amount` times a rate in basis points, in whole cents.
pub(crate) fn share(amount: i64, rate: i64) -> i64 {
    (amount * rate + 5000) / 10000
}

/// An amount for people, such as `12.30`.
pub fn format(cents: i64) -> String {
    format!("{}.{}", cents / 100, cents % 100)
}
