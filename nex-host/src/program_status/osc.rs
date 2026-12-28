//! Finding operating system commands (`ESC ] … BEL`) in what a program prints, which may be
//! split anywhere between two reads.

/// Longest body kept; longer ones (images, say) are skipped.
const MAX_OSC: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    /// Just saw `ESC`.
    Esc,
    /// Inside `ESC ]`, collecting the body.
    Osc,
    /// Saw `ESC` inside an OSC: `\` ends it.
    OscEsc,
    /// Inside an OSC too long to keep: wait for its end.
    Skip,
    SkipEsc,
}

/// Hands on the body of each OSC in a stream of output.
#[derive(Debug, Default)]
pub struct OscScanner {
    state: State,
    buf: Vec<u8>,
}

impl OscScanner {
    /// Scan the next chunk of output, calling `on_osc` with the body of each OSC it completes.
    pub fn feed(&mut self, bytes: &[u8], mut on_osc: impl FnMut(&[u8])) {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == State::Ground {
                // Most output has no escapes worth a look: jump to the next one.
                match bytes[i..].iter().position(|&b| b == 0x1b) {
                    Some(at) => {
                        i += at + 1;
                        self.state = State::Esc;
                    }
                    None => break,
                }
                continue;
            }
            let b = bytes[i];
            i += 1;
            self.state = match (self.state, b) {
                (State::Esc, b']') => {
                    self.buf.clear();
                    State::Osc
                }
                (State::Esc, 0x1b) => State::Esc,
                (State::Osc, 0x07) | (State::OscEsc, b'\\') => {
                    on_osc(&self.buf);
                    State::Ground
                }
                (State::Osc, 0x1b) => State::OscEsc,
                (State::Osc, _) if self.buf.len() >= MAX_OSC => State::Skip,
                (State::Osc, b) => {
                    self.buf.push(b);
                    State::Osc
                }
                // Another escape cuts the OSC short; `ESC ESC` starts over.
                (State::OscEsc, b']') => {
                    self.buf.clear();
                    State::Osc
                }
                (State::OscEsc | State::SkipEsc, 0x1b) => State::Esc,
                (State::Skip, 0x07) | (State::SkipEsc, b'\\') => State::Ground,
                (State::Skip, 0x1b) => State::SkipEsc,
                (State::Skip | State::SkipEsc, _) => State::Skip,
                _ => State::Ground,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bodies(chunks: &[&[u8]]) -> Vec<String> {
        let mut s = OscScanner::default();
        let mut out = Vec::new();
        for c in chunks {
            s.feed(c, |b| out.push(String::from_utf8_lossy(b).into_owned()));
        }
        out
    }

    #[test]
    fn finds_every_osc_however_it_is_split() {
        let text = b"a\x1b]0;one\x07b\x1b[31m\x1b]7501;state=idle\x1b\\c";
        for cut in 0..text.len() {
            assert_eq!(bodies(&[&text[..cut], &text[cut..]]), ["0;one", "7501;state=idle"], "cut at {cut}");
        }
    }

    #[test]
    fn a_body_too_long_is_skipped_and_the_next_is_found() {
        let long = [b"\x1b]1337;".as_slice(), &[b'x'; MAX_OSC], b"\x07\x1b]0;t\x07"].concat();
        assert_eq!(bodies(&[&long]), ["0;t"]);
    }
}
