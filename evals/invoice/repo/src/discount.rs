use crate::money::share;

pub(crate) fn discount(gross: i64, rate: i64) -> i64 {
    share(gross, rate)
}
