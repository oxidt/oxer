/// The tax on an amount.
pub(crate) fn tax(net: i64, rate: i64) -> i64 {
    (net as f64 * rate as f64 / 10000.0) as i64
}
