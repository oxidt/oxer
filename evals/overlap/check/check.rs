use overlap::{Interval, count_overlaps};
use std::time::Duration;

/// Intervals from a fixed sequence, some of them empty or reversed.
fn intervals(n: usize, range: i64, length: i64) -> Vec<Interval> {
    let mut x = 42u64;
    let mut next = |max: i64| {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((x >> 33) as i64) % max
    };
    (0..n)
        .map(|_| {
            let start = next(range) - range / 2;
            Interval {
                start,
                end: start + next(length) - length / 10,
            }
        })
        .collect()
}

fn slow(all: &[Interval]) -> u64 {
    let pairs = (0..all.len()).flat_map(|i| (i + 1..all.len()).map(move |j| (i, j)));
    pairs.filter(|&(i, j)| all[i].overlaps(all[j])).count() as u64
}

#[test]
fn same_results() {
    for (n, range, length) in [
        (0, 9, 9),
        (1, 9, 9),
        (50, 10, 20),
        (300, 1000, 50),
        (300, 20, 11),
    ] {
        let all = intervals(n, range, length);
        assert_eq!(count_overlaps(&all), slow(&all), "{n} {range} {length}");
    }
}

#[test]
fn extremes() {
    let all = [Interval {
        start: i64::MIN,
        end: i64::MAX,
    }; 3];
    assert_eq!(count_overlaps(&all), 3);
    assert_eq!(count_overlaps(&[Interval { start: 3, end: 3 }; 3]), 0);
}

#[test]
fn fast() {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let all = vec![Interval { start: 0, end: 1 }; 200_000];
        send.send((
            count_overlaps(&all),
            count_overlaps(&intervals(200_000, 1 << 30, 1 << 20)),
        ))
    });
    // Generous, since other evals share the machine.
    let (all, _) = receive
        .recv_timeout(Duration::from_secs(10))
        .expect("too slow");
    assert_eq!(all, 200_000 * 199_999 / 2);
}
