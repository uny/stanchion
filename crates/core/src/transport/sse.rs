//! A server-sent-events decoder that holds nothing back: bytes go in as they arrive, and an
//! event comes out with the byte that completes it.
//!
//! Only `data` is kept. `event`, `id`, `retry` and comments say nothing an OpenAI-compatible
//! stream uses, and a gateway's `: keep-alive` comment is one of them.

/// More than any one event holds, and a bound on what a gateway that never ends a line can
/// make the core keep.
const MAX_EVENT: usize = 16 * 1024 * 1024;

const BOM: &[u8] = b"\xef\xbb\xbf";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct TooLong;

#[derive(Default)]
pub(super) struct Decoder {
    /// The line being read, without its ending.
    line: Vec<u8>,
    /// The `data` of the event being read, each line followed by a newline.
    data: Vec<u8>,
    /// The last byte was a CR, so an LF that follows belongs to the same line ending.
    after_cr: bool,
    started: bool,
}

impl Decoder {
    /// Takes the next bytes of the stream and appends the data of each event they complete.
    pub(super) fn push(
        &mut self,
        bytes: &[u8],
        events: &mut impl Extend<Vec<u8>>,
    ) -> Result<(), TooLong> {
        for &byte in bytes {
            let after_cr = std::mem::replace(&mut self.after_cr, byte == b'\r');
            match byte {
                b'\n' if after_cr => {}
                b'\n' | b'\r' => events.extend(self.end_line()),
                _ if self.line.len() + self.data.len() >= MAX_EVENT => return Err(TooLong),
                _ => self.line.push(byte),
            }
        }
        Ok(())
    }

    /// What is left when the stream ends: the data of an event no blank line completed. The
    /// standard discards it, and so does the caller, but for a final marker.
    pub(super) fn finish(mut self) -> Option<Vec<u8>> {
        self.end_line().or_else(|| self.take_event())
    }

    fn end_line(&mut self) -> Option<Vec<u8>> {
        let mut line = std::mem::take(&mut self.line);
        if !std::mem::replace(&mut self.started, true) && line.starts_with(BOM) {
            line.drain(..BOM.len());
        }
        if line.is_empty() {
            return self.take_event();
        }
        let (field, value) = match line.iter().position(|&b| b == b':') {
            Some(colon) => (&line[..colon], &line[colon + 1..]),
            None => (&line[..], &[][..]),
        };
        if field == b"data" {
            self.data
                .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
            self.data.push(b'\n');
        }
        None
    }

    fn take_event(&mut self) -> Option<Vec<u8>> {
        let mut data = std::mem::take(&mut self.data);
        data.pop().map(|_| data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> Vec<String> {
        let mut decoder = Decoder::default();
        let mut events = Vec::new();
        for chunk in chunks {
            decoder.push(chunk, &mut events).unwrap();
        }
        events
            .into_iter()
            .map(|e| String::from_utf8(e).unwrap())
            .collect()
    }

    const STREAM: &str = "\u{feff}: hello\r\nevent: x\r\ndata: こんにちは\r\n\r\n\
                          data:one\ndata: two\n\n\n: keep-alive\n\nid: 3\rdata\r\rdata:  x\n\n";

    #[test]
    fn events_do_not_depend_on_where_the_bytes_were_cut() {
        let expected = ["こんにちは", "one\ntwo", "", " x"];
        assert_eq!(decode([STREAM.as_bytes()]), expected);
        for size in 1..STREAM.len() {
            assert_eq!(decode(STREAM.as_bytes().chunks(size)), expected, "{size}");
        }
    }

    #[test]
    fn an_event_comes_out_with_the_byte_that_completes_it() {
        let mut decoder = Decoder::default();
        let mut events: Vec<Vec<u8>> = Vec::new();
        decoder.push(b"data: a\r\n", &mut events).unwrap();
        assert!(events.is_empty());
        // The LF of a CRLF pair may be a packet away; the CR is enough.
        decoder.push(b"\r", &mut events).unwrap();
        assert_eq!(events, [b"a"]);
        decoder.push(b"\ndata: b\n\n", &mut events).unwrap();
        assert_eq!(events, [b"a", b"b"]);
    }

    #[test]
    fn an_event_the_stream_did_not_complete_is_only_in_finish() {
        let mut decoder = Decoder::default();
        let mut events: Vec<Vec<u8>> = Vec::new();
        decoder.push(b"data: [DONE]", &mut events).unwrap();
        assert!(events.is_empty());
        assert_eq!(decoder.finish().unwrap(), b"[DONE]");
        assert_eq!(Decoder::default().finish(), None);
    }

    #[test]
    fn an_event_without_end_is_refused() {
        let mut decoder = Decoder::default();
        let mut events: Vec<Vec<u8>> = Vec::new();
        let block = vec![b'x'; MAX_EVENT];
        assert_eq!(decoder.push(&block, &mut events), Ok(()));
        assert_eq!(decoder.push(b"x", &mut events), Err(TooLong));
    }
}
