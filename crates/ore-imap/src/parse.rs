//! The pieces IMAP responses are made of (RFC 3501 §9): atoms, numbers, quoted strings,
//! literals, NIL and parenthesized lists, read off a whole response by a cursor. What a piece
//! means is the response's to say ([`response`](crate::response)); a piece Ore doesn't read is
//! passed over whole ([`Cursor::skip_value`]).

use std::mem;

use crate::Error;

/// How deep parenthesized lists nest before Ore stops reading them.
const MAX_DEPTH: usize = 32;

/// Where reading a response has got to.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    /// The literals not read yet, each by where in the line it comes ([`Received`](crate::reader::Received)).
    literals: Vec<(usize, Vec<u8>)>,
    /// Whether what is read holds strings, numbers, NIL and lists alone ([`among_strings`](Self::among_strings)).
    among_strings: bool,
}

impl<'a> Cursor<'a> {
    /// The start of a line that `literals` come in, as the reader set them apart.
    pub(crate) fn new(bytes: &'a [u8], literals: Vec<(usize, Vec<u8>)>) -> Self {
        Self { bytes, at: 0, literals, among_strings: false }
    }

    pub(crate) fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// Whether what comes next is `bytes`, any letters in any case.
    pub(crate) fn looking_at(&self, bytes: &[u8]) -> bool {
        self.bytes.get(self.at..self.at + bytes.len()).is_some_and(|next| next.eq_ignore_ascii_case(bytes))
    }

    /// Reads `byte` if it comes next.
    pub(crate) fn eat(&mut self, byte: u8) -> bool {
        let next = self.peek() == Some(byte);
        if next {
            self.at += 1;
        }
        next
    }

    /// Reads `bytes`, any letters in any case, if they come next.
    pub(crate) fn eat_word(&mut self, bytes: &[u8]) -> bool {
        let next = self.looking_at(bytes);
        if next {
            self.at += bytes.len();
        }
        next
    }

    pub(crate) fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.eat(byte) { Ok(()) } else { Err(self.garbled(&format!("“{}”", char::from(byte)))) }
    }

    pub(crate) fn space(&mut self) -> Result<(), Error> {
        self.expect(b' ')
    }

    /// Passes over the spaces that come next, however many: values are told apart by one, but
    /// servers write more, or one before a list or a line ends.
    pub(crate) fn spaces(&mut self) {
        while self.eat(b' ') {}
    }

    /// What `read` reads next: none when it can't, with nothing of it read.
    pub(crate) fn attempt<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Error>) -> Option<T> {
        let start = self.at;
        let read = read(self).ok();
        if read.is_none() {
            self.at = start;
        }
        read
    }

    /// What `read` reads of a value that holds strings, numbers, NIL and lists alone, as a MIME tree
    /// does: a quote in one of its strings the server left as it is (iCloud, of a name in quotes)
    /// doesn't end the string where no such value follows.
    pub(crate) fn among_strings<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        self.among_strings = true;
        let read = read(self);
        self.among_strings = false;
        read
    }

    /// Whether the response has been read to its line end.
    pub(crate) fn at_end(&self) -> bool {
        matches!(&self.bytes[self.at..], b"" | b"\n" | b"\r\n")
    }

    /// An atom: the characters up to a space, a bracket, a parenthesis or the line end.
    pub(crate) fn atom(&mut self) -> Result<&'a str, Error> {
        let start = self.at;
        while self.peek().is_some_and(is_atom_char) {
            self.at += 1;
        }
        self.text(start)
    }

    /// An atom that may hold brackets, as a flag or a mailbox's name may (`[Gmail]/Sent`).
    pub(crate) fn astring_atom(&mut self) -> Result<&'a str, Error> {
        let start = self.at;
        while self.peek().is_some_and(|byte| is_atom_char(byte) || byte == b'[' || byte == b']') {
            self.at += 1;
        }
        self.text(start)
    }

    /// A number, as many digits as there are.
    pub(crate) fn number(&mut self) -> Result<u64, Error> {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        let digits = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or_default();
        digits.parse().map_err(|_| self.garbled("a number"))
    }

    /// A number that fits 32 bits, as message numbers and UIDs do.
    pub(crate) fn number32(&mut self) -> Result<u32, Error> {
        let number = self.number()?;
        u32::try_from(number).map_err(|_| self.garbled("a 32-bit number"))
    }

    /// A quoted string or a literal, as the bytes it stands for.
    pub(crate) fn string(&mut self) -> Result<Vec<u8>, Error> {
        match self.peek() {
            Some(b'"') => self.quoted(),
            Some(b'{') => self.literal(),
            _ => Err(self.garbled("a string")),
        }
    }

    /// A string, or NIL for none.
    pub(crate) fn nstring(&mut self) -> Result<Option<Vec<u8>>, Error> {
        if self.eat_word(b"NIL") { Ok(None) } else { self.string().map(Some) }
    }

    /// An atom (brackets allowed) or a string, as the bytes it stands for.
    pub(crate) fn astring(&mut self) -> Result<Vec<u8>, Error> {
        match self.peek() {
            Some(b'"' | b'{') => self.string(),
            _ => self.astring_atom().map(|atom| atom.as_bytes().to_vec()),
        }
    }

    /// The rest of the line, as text.
    pub(crate) fn rest(&mut self) -> String {
        String::from_utf8_lossy(self.rest_as_sent()).into_owned()
    }

    /// The rest of the line, in whatever charset the server wrote it.
    pub(crate) fn rest_as_sent(&mut self) -> &'a [u8] {
        let rest = &self.bytes[self.at..];
        self.at = self.bytes.len();
        let rest = rest.strip_suffix(b"\n").unwrap_or(rest);
        rest.strip_suffix(b"\r").unwrap_or(rest)
    }

    /// A parenthesized list of flags, or of a mailbox's attributes, each as written: whatever it is
    /// made of, up to a space or the list's end. A backslash starts another, as some servers run
    /// them together (`\\Sent\\HasNoChildren`).
    pub(crate) fn flag_list(&mut self) -> Result<Vec<String>, Error> {
        self.list_of(|cursor| {
            let start = cursor.at;
            while cursor.peek().is_some_and(|byte| {
                !matches!(byte, b' ' | b'(' | b')' | b'\r' | b'\n') && (byte != b'\\' || cursor.at == start)
            }) {
                cursor.at += 1;
            }
            let flag = String::from_utf8_lossy(&cursor.bytes[start..cursor.at]).into_owned();
            if flag.is_empty() { Err(cursor.garbled("a flag")) } else { Ok(flag) }
        })
    }

    /// A parenthesized list of atoms (brackets allowed) and strings, as the bytes each stands for:
    /// Gmail's labels.
    pub(crate) fn astring_list(&mut self) -> Result<Vec<Vec<u8>>, Error> {
        self.list_of(Self::astring)
    }

    /// A parenthesized list of what `read` reads.
    fn list_of<T>(&mut self, read: impl Fn(&mut Self) -> Result<T, Error>) -> Result<Vec<T>, Error> {
        self.expect(b'(')?;
        self.spaces();
        let mut values = Vec::new();
        while !self.eat(b')') {
            values.push(read(self)?);
            self.spaces();
        }
        Ok(values)
    }

    /// Atoms each after a space, to the line end or the end of a bracket.
    pub(crate) fn atoms_to_end(&mut self) -> Result<Vec<String>, Error> {
        let mut atoms = Vec::new();
        while self.eat(b' ') {
            self.spaces();
            if self.at_end() || self.peek() == Some(b']') {
                break;
            }
            atoms.push(self.atom()?.to_owned());
        }
        Ok(atoms)
    }

    /// Passes over one value whole, whatever it is: an atom (with any section), a number, a
    /// string, NIL or a parenthesized list.
    pub(crate) fn skip_value(&mut self) -> Result<(), Error> {
        self.skip_nested(0)
    }

    fn skip_nested(&mut self, depth: usize) -> Result<(), Error> {
        if depth > MAX_DEPTH {
            return Err(self.garbled("lists nested less deeply"));
        }
        match self.peek() {
            Some(b'"') => self.quoted().map(drop),
            Some(b'{') => self.literal().map(drop),
            Some(b'(') => {
                self.at += 1;
                self.spaces();
                while !self.eat(b')') {
                    self.skip_nested(depth + 1)?;
                    // Not every list has a space between its values: an envelope's addresses and a
                    // multipart's parts run together (RFC 3501 §9).
                    self.spaces();
                }
                Ok(())
            }
            Some(_) => self.skip_atom_with_sections(),
            None => Err(self.garbled("a value")),
        }
    }

    /// An atom with any `[section]` and `<origin>` it carries, as `BODY[HEADER.FIELDS (A B)]<0>`.
    pub(crate) fn skip_atom_with_sections(&mut self) -> Result<(), Error> {
        let start = self.at;
        self.atom()?;
        if self.eat(b'[') {
            self.section_to_bracket()?;
        }
        self.origin()?;
        if self.at == start { Err(self.garbled("a value")) } else { Ok(()) }
    }

    /// Passes over where the piece of a section that was sent starts, `<0>`, if that comes next: some
    /// servers say how long a piece was asked too, `<0.4096>`.
    pub(crate) fn origin(&mut self) -> Result<(), Error> {
        if !self.eat(b'<') {
            return Ok(());
        }
        self.number()?;
        if self.eat(b'.') {
            self.number()?;
        }
        self.expect(b'>')
    }

    /// What a section says, up to and past its `]`: `HEADER.FIELDS (DATE FROM)`, as written.
    pub(crate) fn section_to_bracket(&mut self) -> Result<&'a str, Error> {
        let start = self.at;
        while let Some(byte) = self.peek() {
            if byte == b']' {
                // `BODY[]` asks for the whole message: a section may say nothing.
                let section = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| self.garbled("ASCII"))?;
                self.at += 1;
                return Ok(section);
            }
            if byte == b'\r' || byte == b'\n' {
                break;
            }
            self.at += 1;
        }
        Err(self.garbled("a section’s “]”"))
    }

    /// Passes over what is left of a code, up to and past its `]`.
    pub(crate) fn past_bracket(&mut self) -> Result<(), Error> {
        while let Some(byte) = self.peek() {
            match byte {
                b'"' => drop(self.quoted()?),
                b'\r' | b'\n' => break,
                _ => self.at += 1,
            }
            if byte == b']' {
                return Ok(());
            }
        }
        Err(self.garbled("a code’s “]”"))
    }

    /// Whether the quote that comes next ends its string. One with more right behind it, which no
    /// value has, is part of the string, unescaped by the server.
    fn ends_string(&self) -> bool {
        let behind = &self.bytes[self.at + 1..];
        match behind {
            [] | [b')' | b']' | b'(' | b'\r' | b'\n', ..] => true,
            [b' ', next @ ..] if self.among_strings => is_value_or_end(next),
            [next, ..] => *next == b' ',
        }
    }

    fn quoted(&mut self) -> Result<Vec<u8>, Error> {
        self.expect(b'"')?;
        let mut bytes = Vec::new();
        loop {
            match self.peek() {
                Some(b'"') if self.ends_string() => {
                    self.at += 1;
                    return Ok(bytes);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escaped = self.peek().ok_or_else(|| self.garbled("an escaped character"))?;
                    bytes.push(escaped);
                    self.at += 1;
                }
                Some(b'\r' | b'\n') | None => return Err(self.garbled("a quoted string’s end")),
                Some(byte) => {
                    bytes.push(byte);
                    self.at += 1;
                }
            }
        }
    }

    /// A literal: `{n}` and its line end, then the bytes the reader read there, which are handed
    /// over.
    fn literal(&mut self) -> Result<Vec<u8>, Error> {
        self.expect(b'{')?;
        self.number()?;
        self.eat(b'+');
        self.expect(b'}')?;
        self.eat(b'\r');
        self.expect(b'\n')?;
        match self.literals.binary_search_by_key(&self.at, |(at, _)| *at) {
            Ok(index) => Ok(mem::take(&mut self.literals[index].1)),
            Err(_) => Err(self.garbled("the bytes a literal said come")),
        }
    }

    fn text(&self, start: usize) -> Result<&'a str, Error> {
        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| self.garbled("ASCII"))?;
        if text.is_empty() { Err(self.garbled("an atom")) } else { Ok(text) }
    }

    /// The error for a response that doesn't hold what was looked for here.
    pub(crate) fn garbled(&self, looked_for: &str) -> Error {
        let line = String::from_utf8_lossy(&self.bytes[..self.bytes.len().min(200)]);
        Error::Garbled(format!("Looked for {looked_for} at byte {} of “{}”.", self.at, line.trim_end()))
    }
}

/// Whether `bytes`, past a string among strings, numbers, NIL and lists, go on with one of those or end
/// the list.
fn is_value_or_end(bytes: &[u8]) -> bool {
    // Of lists, what the innermost starts with.
    let start = bytes.iter().position(|byte| !matches!(byte, b' ' | b'(')).unwrap_or(bytes.len());
    let bytes = &bytes[start..];
    let word = bytes.iter().position(|&byte| !is_atom_char(byte)).map_or(bytes, |end| &bytes[..end]);
    match bytes {
        [] | [b'"' | b')' | b'{' | b'\r' | b'\n', ..] => true,
        _ => !word.is_empty() && word.iter().all(u8::is_ascii_digit) || word.eq_ignore_ascii_case(b"NIL"),
    }
}

/// Whether `byte` may be part of an atom: anything but a control, a space and `(){"[]`. Looser
/// than RFC 3501's ATOM-CHAR about `\`, `%` and `*`, which flags and wildcards carry, and about
/// the 8-bit bytes of a server writing UTF-8; stricter about `[`, which ends the name of a
/// FETCH item before its section (`BODY[HEADER]`).
fn is_atom_char(byte: u8) -> bool {
    !matches!(byte, 0x00..=0x20 | 0x7f | b'(' | b')' | b'{' | b'"' | b'[' | b']')
}

#[cfg(test)]
mod tests;
