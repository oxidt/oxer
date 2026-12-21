//! Per-job raw scrollback and the smaller view returned to the model.
use std::io::Write;

const RAW_LIMIT: usize = 4 * 1024 * 1024;
const PAGE: usize = 16000;

#[derive(Default)]
pub(crate) struct Capture {
    raw: Vec<u8>,
    total: usize,
    view: Output,
}

impl Capture {
    pub fn push(&mut self, data: &[u8]) {
        self.total += data.len();
        self.raw
            .extend_from_slice(&data[..data.len().min(RAW_LIMIT - self.raw.len())]);
        self.view.push(data);
    }

    pub fn page(&self, offset: usize) -> String {
        if offset >= self.raw.len() {
            return format!(
                "No more retained output. Kept {} of {} bytes.",
                self.raw.len(),
                self.total
            );
        }
        let end = (offset + PAGE).min(self.raw.len());
        format!(
            "bytes {offset}..{end} of {} ({} retained)\n{}",
            self.total,
            self.raw.len(),
            String::from_utf8_lossy(&self.raw[offset..end])
        )
    }

    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.view).render()
    }
}

// Collapse only consecutive, recognized progress lines. Keep all other text,
// including test failures and compiler diagnostics, in its original order.
fn progress(line: &[u8]) -> Option<&'static str> {
    let line = line.trim_ascii();
    if line.starts_with(b"test ") && line.ends_with(b" ... ok") {
        return Some("tests passed");
    }
    for (prefix, summary) in [
        ("Compiling", "crates compiling"),
        ("Checking", "crates checking"),
        ("Fresh", "crates up to date"),
    ] {
        if line
            .strip_prefix(prefix.as_bytes())
            .is_some_and(|s| s.starts_with(b" ") && s.windows(2).any(|p| p == b" v"))
        {
            return Some(summary);
        }
    }
    let line = line.strip_prefix(b"remote: ").unwrap_or(line);
    for prefix in [
        "Receiving objects:",
        "Resolving deltas:",
        "Updating files:",
        "Compressing objects:",
        "Counting objects:",
    ] {
        if line.starts_with(prefix.as_bytes()) && line.contains(&b'%') && !line.ends_with(b"done.")
        {
            return Some("git progress lines");
        }
    }
    None
}

#[derive(Default)]
struct Output {
    pending: Vec<u8>,
    run: Option<(&'static str, usize, Vec<u8>)>,
    head: Vec<u8>,
    tail: Vec<u8>,
    errors: Vec<u8>,
    skipped: usize,
}

impl Output {
    fn push(&mut self, data: &[u8]) {
        for part in data.split_inclusive(|c| matches!(c, b'\n' | b'\r')) {
            self.pending.extend_from_slice(part);
            if self.pending.len() < 8192 && !matches!(part.last(), Some(b'\n' | b'\r')) {
                continue;
            }
            let mut line = std::mem::take(&mut self.pending);
            if let Some(kind) = progress(&line) {
                if let Some((prev, n, _)) = &mut self.run
                    && kind == *prev
                {
                    *n += 1;
                } else {
                    self.flush_run();
                    self.run = Some((kind, 1, line.clone()));
                }
            } else {
                self.flush_run();
                self.append(&line);
            }
            line.clear();
            self.pending = line;
        }
    }

    fn flush_run(&mut self) {
        if let Some((kind, count, mut first)) = self.run.take() {
            if count > 1 {
                first.clear();
                writeln!(first, "[{count} {kind}]").unwrap();
            }
            self.append(&first);
        }
    }

    fn append(&mut self, chunk: &[u8]) {
        let n = chunk.len().min(8000 - self.head.len());
        self.head.extend_from_slice(&chunk[..n]);
        self.tail.extend_from_slice(&chunk[n..]);
        if self.tail.len() > 24000 {
            let end = self.tail.len() - 16000;
            let split = self.tail[..end]
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(end, |p| p + 1);
            for line in self.tail[..split].split(|b| *b == b'\n') {
                if self.errors.len() >= 4000 {
                    break;
                }
                if line.starts_with(b"error")
                    || line.starts_with(b"failures:")
                    || line.ends_with(b"FAILED")
                {
                    self.errors.extend_from_slice(&line[..line.len().min(500)]);
                    self.errors.push(b'\n');
                }
            }
            self.tail.drain(..split);
            self.skipped += split;
        }
    }

    fn render(mut self) -> String {
        self.flush_run();
        let last = std::mem::take(&mut self.pending);
        self.append(&last);
        let mut text = self.head;
        if self.skipped > 0 {
            text.extend_from_slice(
                format!(
                    "\n[{} bytes omitted, selected diagnostics follow]\n",
                    self.skipped
                )
                .as_bytes(),
            );
            text.extend(self.errors);
        }
        text.extend(self.tail);
        String::from_utf8_lossy(&text).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_output_preserves_a_compiler_error_in_the_middle() {
        let log = format!(
            "{}\nerror[E0308]: mismatched types\n{}\ndone",
            "a".repeat(60000),
            "b".repeat(60000)
        );
        let mut output = Capture::default();
        for chunk in log.as_bytes().chunks(4096) {
            output.push(chunk);
        }
        let text = output.take();
        assert!(
            text.contains("error[E0308]: mismatched types"),
            "missing diagnostic"
        );
        assert!(text.len() < 37000 && text.ends_with("done"));
    }

    #[test]
    fn progress_collapses_across_chunks_but_failures_are_verbatim() {
        let mut log = Capture::default();
        let raw = "  Compiling abc v1\n  Compiling def v2\ntest one ... ok\ntest two ... ok\ntest three ... FAILED\nerror[E0308]: mismatched types\n  --> src/lib.rs:1:1\nReceiving objects: 1%\rReceiving objects: 2%\rReceiving objects: 100%, done.\n";
        for part in raw.as_bytes().chunks(3) {
            log.push(part);
        }
        let text = log.take();
        assert!(text.contains("[2 crates compiling]\n[2 tests passed]\ntest three ... FAILED\nerror[E0308]: mismatched types\n  --> src/lib.rs:1:1"));
        assert!(text.contains("[2 git progress lines]\nReceiving objects: 100%, done."));
        assert!(log.page(0).ends_with(raw));
        assert!(log.page(8).ends_with(&raw[8..]));
        assert!(log.take().is_empty());
    }

    #[test]
    fn bounded_raw_pages_survive_yields() {
        let mut log = Capture::default();
        log.push(b"plain\npartial");
        assert_eq!(log.take(), "plain\npartial");
        for _ in 0..600 {
            log.push(&[b'a'; 8192]);
        }
        log.push(b"\nerror: still here\n");
        assert!(log.take().contains("error: still here"));
        assert_eq!(log.raw.len(), RAW_LIMIT);
        assert!(log.page(usize::MAX).contains("No more"));
        assert!(log.page(0).contains("0..16000"));
    }
}
