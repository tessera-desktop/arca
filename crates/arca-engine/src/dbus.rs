//! Minimal pure-`std` D-Bus wire protocol v1 client over Unix domain sockets.
//!
//! Built specifically so `arca-engine` can talk directly to system services
//! (currently `org.freedesktop.UDisks2`) without spawning external CLI helpers
//! or pulling in an async D-Bus runtime.
//!
//! Implements the subset of the [D-Bus Specification](https://dbus.freedesktop.org/doc/dbus-specification.html)
//! needed for synchronous method calls:
//! - Unix domain socket transport (`DBUS_SYSTEM_BUS_ADDRESS` or
//!   `/run/dbus/system_bus_socket`).
//! - SASL `EXTERNAL` authentication using the process's effective UID.
//! - Little-endian message encoding and endian-agnostic (LE/BE) decoding.
//! - `Hello`, typed `METHOD_CALL` / `METHOD_RETURN` / `ERROR` dispatch, and
//!   skipping interleaved `SIGNAL` messages while waiting for a reply.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// D-Bus protocol major version.
pub const PROTOCOL_VERSION: u8 = 1;

/// D-Bus message type: method call.
pub const MESSAGE_METHOD_CALL: u8 = 1;
/// D-Bus message type: method return.
pub const MESSAGE_METHOD_RETURN: u8 = 2;
/// D-Bus message type: error reply.
pub const MESSAGE_ERROR: u8 = 3;
/// D-Bus message type: signal.
pub const MESSAGE_SIGNAL: u8 = 4;

/// Header flag permitting the peer (and polkit) to prompt interactively.
pub const FLAG_ALLOW_INTERACTIVE_AUTHORIZATION: u8 = 0x04;

/// Maximum D-Bus message size accepted from the bus (16 MiB).
const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum length of a single SASL negotiation line.
const MAX_SASL_LINE_BYTES: usize = 4096;

/// Header field codes defined by the D-Bus specification.
const FIELD_PATH: u8 = 1;
const FIELD_INTERFACE: u8 = 2;
const FIELD_MEMBER: u8 = 3;
const FIELD_ERROR_NAME: u8 = 4;
const FIELD_REPLY_SERIAL: u8 = 5;
const FIELD_DESTINATION: u8 = 6;
const FIELD_SENDER: u8 = 7;
const FIELD_SIGNATURE: u8 = 8;
const FIELD_UNIX_FDS: u8 = 9;

/// A typed D-Bus variant value (`v`) covering the types used by UDisks2 calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Variant {
    Bool(bool),
    U32(u32),
    String(String),
    ObjectPath(String),
}

/// Decoded header fields of a D-Bus message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeaderFields {
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub error_name: Option<String>,
    pub reply_serial: Option<u32>,
    pub destination: Option<String>,
    pub sender: Option<String>,
    pub signature: Option<String>,
}

/// One D-Bus wire message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub msg_type: u8,
    pub flags: u8,
    pub serial: u32,
    pub little_endian: bool,
    pub fields: HeaderFields,
    pub body: Vec<u8>,
}

impl Message {
    /// Create a decoder positioned at the start of this message's body.
    #[must_use]
    pub fn body_decoder(&self) -> Decoder<'_> {
        Decoder::new(&self.body, self.little_endian)
    }

    /// Format a `MESSAGE_ERROR` reply into a human-readable message.
    #[must_use]
    pub fn format_error(&self) -> String {
        let name = self
            .fields
            .error_name
            .as_deref()
            .unwrap_or("org.freedesktop.DBus.Error.Failed");
        let detail = if self
            .fields
            .signature
            .as_deref()
            .is_some_and(|sig| sig.starts_with('s'))
        {
            self.body_decoder().read_string().ok()
        } else {
            None
        };
        match detail {
            Some(text) if !text.trim().is_empty() => format!("{name}: {}", text.trim()),
            _ => name.to_string(),
        }
    }
}

/// Little-endian D-Bus wire encoder.
#[derive(Clone, Debug, Default)]
pub struct Encoder {
    buf: Vec<u8>,
}

impl Encoder {
    #[must_use]
    pub fn new() -> Encoder {
        Encoder { buf: Vec::new() }
    }

    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    fn align(&mut self, alignment: usize) {
        let pad = (alignment - (self.buf.len() % alignment)) % alignment;
        self.buf.resize(self.buf.len() + pad, 0);
    }

    pub fn write_u8(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub fn write_bool(&mut self, value: bool) {
        self.write_u32(u32::from(value));
    }

    pub fn write_u32(&mut self, value: u32) {
        self.align(4);
        self.buf.extend_from_slice(&value.to_le_bytes());
    }

    pub fn write_string(&mut self, value: &str) {
        self.write_u32(value.len() as u32);
        self.buf.extend_from_slice(value.as_bytes());
        self.buf.push(0);
    }

    pub fn write_object_path(&mut self, value: &str) {
        self.write_string(value);
    }

    pub fn write_signature(&mut self, value: &str) {
        debug_assert!(value.len() <= u8::MAX as usize);
        self.buf.push(value.len() as u8);
        self.buf.extend_from_slice(value.as_bytes());
        self.buf.push(0);
    }

    pub fn write_variant(&mut self, value: &Variant) {
        match value {
            Variant::Bool(v) => {
                self.write_signature("b");
                self.write_bool(*v);
            }
            Variant::U32(v) => {
                self.write_signature("u");
                self.write_u32(*v);
            }
            Variant::String(v) => {
                self.write_signature("s");
                self.write_string(v);
            }
            Variant::ObjectPath(v) => {
                self.write_signature("o");
                self.write_object_path(v);
            }
        }
    }

    /// Encode an `a{sv}` dictionary.
    ///
    /// Per the D-Bus specification, the 4-byte array length is followed by
    /// padding to the element alignment (8 bytes for dict entries) even when
    /// the dictionary is empty, and that padding is excluded from the length.
    pub fn write_dict(&mut self, entries: &[(&str, Variant)]) {
        self.align(4);
        let len_pos = self.buf.len();
        self.buf.extend_from_slice(&[0u8; 4]);
        self.align(8);
        let start = self.buf.len();
        for (key, value) in entries {
            self.align(8);
            self.write_string(key);
            self.write_variant(value);
        }
        let byte_len = (self.buf.len() - start) as u32;
        self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
    }

    /// Encode an `as` or `ao` array of strings/object paths.
    pub fn write_string_array(&mut self, items: &[&str]) {
        self.align(4);
        let len_pos = self.buf.len();
        self.buf.extend_from_slice(&[0u8; 4]);
        // Element alignment for `s`/`o` is 4, already satisfied after the u32 length.
        let start = self.buf.len();
        for item in items {
            self.write_string(item);
        }
        let byte_len = (self.buf.len() - start) as u32;
        self.buf[len_pos..len_pos + 4].copy_from_slice(&byte_len.to_le_bytes());
    }
}

/// Endian-agnostic D-Bus wire decoder.
#[derive(Clone, Debug)]
pub struct Decoder<'a> {
    buf: &'a [u8],
    pos: usize,
    base_offset: usize,
    little_endian: bool,
}

impl<'a> Decoder<'a> {
    #[must_use]
    pub fn new(buf: &'a [u8], little_endian: bool) -> Decoder<'a> {
        Decoder {
            buf,
            pos: 0,
            base_offset: 0,
            little_endian,
        }
    }

    fn with_base(buf: &'a [u8], base_offset: usize, little_endian: bool) -> Decoder<'a> {
        Decoder {
            buf,
            pos: 0,
            base_offset,
            little_endian,
        }
    }

    fn align(&mut self, alignment: usize) -> Result<(), String> {
        let abs = self.base_offset + self.pos;
        let pad = (alignment - (abs % alignment)) % alignment;
        if self.pos + pad > self.buf.len() {
            return Err("truncated D-Bus alignment padding".to_string());
        }
        self.pos += pad;
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.buf.len() {
            return Err("truncated D-Bus payload".to_string());
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    pub fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    pub fn read_u16(&mut self) -> Result<u16, String> {
        self.align(2)?;
        let bytes: [u8; 2] = self.take(2)?.try_into().expect("2 bytes");
        Ok(if self.little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    pub fn read_u32(&mut self) -> Result<u32, String> {
        self.align(4)?;
        let bytes: [u8; 4] = self.take(4)?.try_into().expect("4 bytes");
        Ok(if self.little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    pub fn read_u64(&mut self) -> Result<u64, String> {
        self.align(8)?;
        let bytes: [u8; 8] = self.take(8)?.try_into().expect("8 bytes");
        Ok(if self.little_endian {
            u64::from_le_bytes(bytes)
        } else {
            u64::from_be_bytes(bytes)
        })
    }

    pub fn read_bool(&mut self) -> Result<bool, String> {
        match self.read_u32()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(format!("invalid D-Bus boolean value: {other}")),
        }
    }

    pub fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_u32()? as usize;
        let bytes = self.take(len)?;
        let nul = self.read_u8()?;
        if nul != 0 {
            return Err("D-Bus string missing trailing NUL".to_string());
        }
        std::str::from_utf8(bytes)
            .map(str::to_string)
            .map_err(|error| format!("invalid UTF-8 in D-Bus string: {error}"))
    }

    pub fn read_signature(&mut self) -> Result<String, String> {
        let len = self.read_u8()? as usize;
        let bytes = self.take(len)?;
        let nul = self.read_u8()?;
        if nul != 0 {
            return Err("D-Bus signature missing trailing NUL".to_string());
        }
        std::str::from_utf8(bytes)
            .map(str::to_string)
            .map_err(|error| format!("invalid UTF-8 in D-Bus signature: {error}"))
    }

    pub fn read_variant(&mut self) -> Result<Variant, String> {
        let sig = self.read_signature()?;
        match sig.as_str() {
            "b" => Ok(Variant::Bool(self.read_bool()?)),
            "u" => Ok(Variant::U32(self.read_u32()?)),
            "s" => Ok(Variant::String(self.read_string()?)),
            "o" => Ok(Variant::ObjectPath(self.read_string()?)),
            other => Err(format!("unsupported D-Bus variant signature `{other}`")),
        }
    }

    /// Decode an `as` or `ao` array.
    pub fn read_string_array(&mut self) -> Result<Vec<String>, String> {
        let byte_len = self.read_u32()? as usize;
        let end = self
            .pos
            .checked_add(byte_len)
            .filter(|&end| end <= self.buf.len())
            .ok_or_else(|| "D-Bus array extends past payload".to_string())?;
        let mut items = Vec::new();
        while self.pos < end {
            items.push(self.read_string()?);
        }
        if self.pos != end {
            return Err("D-Bus array element crossed array boundary".to_string());
        }
        Ok(items)
    }

    /// Decode an `a{sv}` dictionary.
    pub fn read_dict(&mut self) -> Result<Vec<(String, Variant)>, String> {
        let byte_len = self.read_u32()? as usize;
        self.align(8)?;
        let end = self
            .pos
            .checked_add(byte_len)
            .filter(|&end| end <= self.buf.len())
            .ok_or_else(|| "D-Bus dict extends past payload".to_string())?;
        let mut entries = Vec::new();
        while self.pos < end {
            self.align(8)?;
            let key = self.read_string()?;
            let value = self.read_variant()?;
            entries.push((key, value));
        }
        if self.pos != end {
            return Err("D-Bus dict entry crossed array boundary".to_string());
        }
        Ok(entries)
    }

    fn skip_basic(&mut self, sig: &str) -> Result<(), String> {
        match sig {
            "y" => {
                self.read_u8()?;
            }
            "n" | "q" => {
                self.read_u16()?;
            }
            "b" | "i" | "u" | "h" => {
                self.read_u32()?;
            }
            "x" | "t" | "d" => {
                self.read_u64()?;
            }
            "s" | "o" => {
                self.read_string()?;
            }
            "g" => {
                self.read_signature()?;
            }
            other => {
                return Err(format!("cannot skip unknown D-Bus header type `{other}`"));
            }
        }
        Ok(())
    }
}

/// Encode a complete D-Bus wire message (little-endian).
#[must_use]
pub fn encode_message(
    msg_type: u8,
    flags: u8,
    serial: u32,
    fields: &HeaderFields,
    body: &[u8],
) -> Vec<u8> {
    let mut enc = Encoder::new();
    // Fixed 12-byte header.
    enc.write_u8(b'l');
    enc.write_u8(msg_type);
    enc.write_u8(flags);
    enc.write_u8(PROTOCOL_VERSION);
    enc.write_u32(body.len() as u32);
    enc.write_u32(serial);

    // Header fields array `a(yv)` starts at offset 12 (length) + 16 (elements).
    let fields_len_pos = enc.buf.len();
    enc.buf.extend_from_slice(&[0u8; 4]);
    let fields_start = enc.buf.len();
    debug_assert_eq!(fields_start, 16);

    let write_field = |enc: &mut Encoder, code: u8, variant: Variant| {
        enc.align(8);
        enc.write_u8(code);
        enc.write_variant(&variant);
    };

    if let Some(path) = &fields.path {
        write_field(&mut enc, FIELD_PATH, Variant::ObjectPath(path.clone()));
    }
    if let Some(interface) = &fields.interface {
        write_field(
            &mut enc,
            FIELD_INTERFACE,
            Variant::String(interface.clone()),
        );
    }
    if let Some(member) = &fields.member {
        write_field(&mut enc, FIELD_MEMBER, Variant::String(member.clone()));
    }
    if let Some(error_name) = &fields.error_name {
        write_field(
            &mut enc,
            FIELD_ERROR_NAME,
            Variant::String(error_name.clone()),
        );
    }
    if let Some(reply_serial) = fields.reply_serial {
        write_field(&mut enc, FIELD_REPLY_SERIAL, Variant::U32(reply_serial));
    }
    if let Some(destination) = &fields.destination {
        write_field(
            &mut enc,
            FIELD_DESTINATION,
            Variant::String(destination.clone()),
        );
    }
    if let Some(sender) = &fields.sender {
        write_field(&mut enc, FIELD_SENDER, Variant::String(sender.clone()));
    }
    if let Some(signature) = &fields.signature
        && !signature.is_empty()
    {
        enc.align(8);
        enc.write_u8(FIELD_SIGNATURE);
        enc.write_signature("g");
        enc.write_signature(signature);
    }

    let fields_len = (enc.buf.len() - fields_start) as u32;
    enc.buf[fields_len_pos..fields_len_pos + 4].copy_from_slice(&fields_len.to_le_bytes());

    // Header must end on an 8-byte boundary before the body begins.
    enc.align(8);
    enc.buf.extend_from_slice(body);
    enc.into_bytes()
}

/// Write a D-Bus message to `writer` and flush.
pub fn write_message(
    writer: &mut impl Write,
    msg_type: u8,
    flags: u8,
    serial: u32,
    fields: &HeaderFields,
    body: &[u8],
) -> Result<(), String> {
    let bytes = encode_message(msg_type, flags, serial, fields, body);
    writer
        .write_all(&bytes)
        .and_then(|()| writer.flush())
        .map_err(|error| format!("D-Bus write failed: {error}"))
}

/// Read one complete D-Bus wire message from `reader`.
pub fn read_message(reader: &mut impl Read) -> Result<Message, String> {
    let mut fixed = [0u8; 16];
    reader
        .read_exact(&mut fixed)
        .map_err(|error| format!("D-Bus read failed: {error}"))?;

    let little_endian = match fixed[0] {
        b'l' => true,
        b'B' => false,
        other => return Err(format!("invalid D-Bus endian byte: 0x{other:02x}")),
    };
    let msg_type = fixed[1];
    let flags = fixed[2];
    let version = fixed[3];
    if version != PROTOCOL_VERSION {
        return Err(format!("unsupported D-Bus protocol version {version}"));
    }

    let read_u32 = |bytes: &[u8]| -> u32 {
        let arr: [u8; 4] = bytes.try_into().expect("4 bytes");
        if little_endian {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        }
    };
    let body_len = read_u32(&fixed[4..8]) as usize;
    let serial = read_u32(&fixed[8..12]);
    let fields_len = read_u32(&fixed[12..16]) as usize;

    let unaligned_header_end = 16usize
        .checked_add(fields_len)
        .ok_or_else(|| "D-Bus header length overflow".to_string())?;
    let header_pad = (8 - (unaligned_header_end % 8)) % 8;
    let header_rest_len = fields_len
        .checked_add(header_pad)
        .ok_or_else(|| "D-Bus header padding overflow".to_string())?;
    let total_len = 16usize
        .checked_add(header_rest_len)
        .and_then(|n| n.checked_add(body_len))
        .ok_or_else(|| "D-Bus message size overflow".to_string())?;
    if total_len > MAX_MESSAGE_BYTES {
        return Err(format!(
            "D-Bus message exceeds {MAX_MESSAGE_BYTES} byte cap ({total_len} bytes)"
        ));
    }

    let mut header_rest = vec![0u8; header_rest_len];
    reader
        .read_exact(&mut header_rest)
        .map_err(|error| format!("D-Bus header read failed: {error}"))?;

    let mut body = vec![0u8; body_len];
    reader
        .read_exact(&mut body)
        .map_err(|error| format!("D-Bus body read failed: {error}"))?;

    let fields = parse_header_fields(&header_rest[..fields_len], little_endian)?;
    Ok(Message {
        msg_type,
        flags,
        serial,
        little_endian,
        fields,
        body,
    })
}

fn parse_header_fields(buf: &[u8], little_endian: bool) -> Result<HeaderFields, String> {
    let mut dec = Decoder::with_base(buf, 16, little_endian);
    let mut fields = HeaderFields::default();
    while dec.pos < buf.len() {
        dec.align(8)?;
        if dec.pos >= buf.len() {
            break;
        }
        let code = dec.read_u8()?;
        let sig = dec.read_signature()?;
        match (code, sig.as_str()) {
            (FIELD_PATH, "o") => fields.path = Some(dec.read_string()?),
            (FIELD_INTERFACE, "s") => fields.interface = Some(dec.read_string()?),
            (FIELD_MEMBER, "s") => fields.member = Some(dec.read_string()?),
            (FIELD_ERROR_NAME, "s") => fields.error_name = Some(dec.read_string()?),
            (FIELD_REPLY_SERIAL, "u") => fields.reply_serial = Some(dec.read_u32()?),
            (FIELD_DESTINATION, "s") => fields.destination = Some(dec.read_string()?),
            (FIELD_SENDER, "s") => fields.sender = Some(dec.read_string()?),
            (FIELD_SIGNATURE, "g") => fields.signature = Some(dec.read_signature()?),
            (FIELD_UNIX_FDS, "u") => {
                let _ = dec.read_u32()?;
            }
            _ => dec.skip_basic(&sig)?,
        }
    }
    Ok(fields)
}

/// A synchronous D-Bus client connection over a Unix domain socket.
pub struct Connection {
    stream: UnixStream,
    next_serial: u32,
}

impl Connection {
    /// Connect to the D-Bus socket at `socket_path`, authenticate with
    /// `AUTH EXTERNAL`, and complete `org.freedesktop.DBus.Hello`.
    pub fn connect(socket_path: &Path, timeout: Duration) -> Result<Connection, String> {
        let mut stream = UnixStream::connect(socket_path).map_err(|error| {
            format!(
                "cannot connect to D-Bus socket {}: {error}",
                socket_path.display()
            )
        })?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        authenticate_external(&mut stream)?;

        let mut conn = Connection {
            stream,
            next_serial: 1,
        };
        let _unique_name = conn.call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
            "",
            &[],
            0,
        )?;
        Ok(conn)
    }

    /// Perform one synchronous `METHOD_CALL` and wait for its matching reply.
    ///
    /// Unsolicited signals or unrelated messages received while waiting are
    /// skipped. A `MESSAGE_ERROR` reply is returned as `Err(...)`.
    #[allow(clippy::too_many_arguments)]
    pub fn call(
        &mut self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        signature: &str,
        body: &[u8],
        flags: u8,
    ) -> Result<Message, String> {
        let serial = self.next_serial;
        self.next_serial = self.next_serial.wrapping_add(1).max(1);

        let fields = HeaderFields {
            path: Some(path.to_string()),
            interface: Some(interface.to_string()),
            member: Some(member.to_string()),
            destination: Some(destination.to_string()),
            signature: (!signature.is_empty()).then(|| signature.to_string()),
            ..HeaderFields::default()
        };
        write_message(
            &mut self.stream,
            MESSAGE_METHOD_CALL,
            flags,
            serial,
            &fields,
            body,
        )?;

        loop {
            let reply = read_message(&mut self.stream)?;
            if reply.fields.reply_serial != Some(serial) {
                continue;
            }
            match reply.msg_type {
                MESSAGE_METHOD_RETURN => return Ok(reply),
                MESSAGE_ERROR => return Err(reply.format_error()),
                _ => continue,
            }
        }
    }
}

fn authenticate_external(stream: &mut UnixStream) -> Result<(), String> {
    let uid_hex = hex_encode(crate::ipc::current_euid().to_string().as_bytes());
    let mut handshake = Vec::with_capacity(1 + 14 + uid_hex.len() + 2);
    // Mandatory single NUL credentials byte before SASL commands.
    handshake.push(0);
    handshake.extend_from_slice(b"AUTH EXTERNAL ");
    handshake.extend_from_slice(uid_hex.as_bytes());
    handshake.extend_from_slice(b"\r\n");

    stream
        .write_all(&handshake)
        .and_then(|()| stream.flush())
        .map_err(|error| format!("D-Bus SASL write failed: {error}"))?;

    let mut line = read_sasl_line(stream)?;
    if line.starts_with("DATA") {
        stream
            .write_all(b"DATA\r\n")
            .and_then(|()| stream.flush())
            .map_err(|error| format!("D-Bus SASL DATA write failed: {error}"))?;
        line = read_sasl_line(stream)?;
    }
    if !line.starts_with("OK ") {
        return Err(format!("D-Bus authentication rejected: {line}"));
    }

    stream
        .write_all(b"BEGIN\r\n")
        .and_then(|()| stream.flush())
        .map_err(|error| format!("D-Bus BEGIN write failed: {error}"))
}

/// Complete the server half of a D-Bus SASL `EXTERNAL` handshake.
///
/// Exposed so in-process mock D-Bus servers in unit and UI tests speak the
/// exact same wire handshake as `dbus-daemon` / `dbus-broker`.
pub fn accept_external_auth(stream: &mut UnixStream) -> io::Result<()> {
    let mut nul = [0u8; 1];
    stream.read_exact(&mut nul)?;
    if nul[0] != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing leading NUL byte",
        ));
    }
    loop {
        let line = read_sasl_line(stream)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if line.starts_with("AUTH EXTERNAL") {
            stream.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")?;
            stream.flush()?;
        } else if line == "BEGIN" {
            return Ok(());
        } else {
            stream.write_all(b"REJECTED EXTERNAL\r\n")?;
            stream.flush()?;
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("unexpected SASL command: {line}"),
            ));
        }
    }
}

fn read_sasl_line(reader: &mut impl Read) -> Result<String, String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while line.len() < MAX_SASL_LINE_BYTES {
        reader
            .read_exact(&mut byte)
            .map_err(|error| format!("D-Bus SASL read failed: {error}"))?;
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            line.truncate(line.len() - 2);
            return String::from_utf8(line)
                .map_err(|error| format!("invalid UTF-8 in D-Bus SASL line: {error}"));
        }
    }
    Err("D-Bus SASL line exceeded maximum length".to_string())
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Locate the Linux system D-Bus Unix domain socket.
///
/// Honours `DBUS_SYSTEM_BUS_ADDRESS` when set (e.g.
/// `unix:path=/run/dbus/system_bus_socket`), otherwise checks
/// `/run/dbus/system_bus_socket`.
#[must_use]
pub fn system_bus_socket() -> Option<PathBuf> {
    if let Ok(address) = std::env::var("DBUS_SYSTEM_BUS_ADDRESS")
        && !address.trim().is_empty()
    {
        return parse_unix_path_address(&address);
    }
    let path = PathBuf::from("/run/dbus/system_bus_socket");
    std::fs::symlink_metadata(&path).is_ok().then_some(path)
}

/// Extract the filesystem socket path from a D-Bus address string such as
/// `unix:path=/run/dbus/system_bus_socket,guid=...`.
fn parse_unix_path_address(address: &str) -> Option<PathBuf> {
    for entry in address.split(';') {
        let Some(rest) = entry.trim().strip_prefix("unix:") else {
            continue;
        };
        for param in rest.split(',') {
            if let Some(raw_path) = param.strip_prefix("path=") {
                let decoded = percent_decode(raw_path);
                if !decoded.is_empty() {
                    return Some(PathBuf::from(decoded));
                }
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::thread;

    #[test]
    fn parses_dbus_system_bus_address() {
        assert_eq!(
            parse_unix_path_address("unix:path=/run/dbus/system_bus_socket"),
            Some(PathBuf::from("/run/dbus/system_bus_socket"))
        );
        assert_eq!(
            parse_unix_path_address("tcp:host=127.0.0.1;unix:path=/tmp/my%20bus,guid=abcd"),
            Some(PathBuf::from("/tmp/my bus"))
        );
        assert_eq!(parse_unix_path_address("unix:abstract=/tmp/dbus"), None);
    }

    #[test]
    fn empty_and_non_empty_dicts_obey_eight_byte_alignment() {
        let mut enc = Encoder::new();
        // Force offset 4 (4-byte aligned, NOT 8-byte aligned) before an empty dict.
        enc.write_u32(7);
        enc.write_dict(&[]);
        // Followed immediately by a non-empty dict.
        enc.write_dict(&[
            ("path", Variant::String("/dev/sda1".into())),
            ("auth.no_user_interaction", Variant::Bool(true)),
        ]);

        let bytes = enc.into_bytes();
        let mut dec = Decoder::new(&bytes, true);
        assert_eq!(dec.read_u32().unwrap(), 7);
        assert_eq!(dec.read_dict().unwrap(), Vec::new());
        assert_eq!(
            dec.read_dict().unwrap(),
            vec![
                ("path".to_string(), Variant::String("/dev/sda1".into())),
                ("auth.no_user_interaction".to_string(), Variant::Bool(true)),
            ]
        );
    }

    #[test]
    fn message_round_trip_and_big_endian_decoding() {
        let mut body = Encoder::new();
        body.write_string("hello");
        body.write_string_array(&["a", "b"]);
        let raw = encode_message(
            MESSAGE_METHOD_RETURN,
            0,
            42,
            &HeaderFields {
                reply_serial: Some(9),
                sender: Some(":1.10".into()),
                signature: Some("sas".into()),
                ..HeaderFields::default()
            },
            &body.into_bytes(),
        );

        let mut slice: &[u8] = &raw;
        let msg = read_message(&mut slice).unwrap();
        assert_eq!(msg.msg_type, MESSAGE_METHOD_RETURN);
        assert_eq!(msg.serial, 42);
        assert_eq!(msg.fields.reply_serial, Some(9));
        assert_eq!(msg.fields.sender.as_deref(), Some(":1.10"));

        let mut dec = msg.body_decoder();
        assert_eq!(dec.read_string().unwrap(), "hello");
        assert_eq!(dec.read_string_array().unwrap(), vec!["a", "b"]);

        // Hand-crafted big-endian METHOD_RETURN with reply_serial = 1 and body "ok".
        let mut be = Vec::new();
        be.extend_from_slice(&[b'B', MESSAGE_METHOD_RETURN, 0, PROTOCOL_VERSION]);
        be.extend_from_slice(&7u32.to_be_bytes()); // body len: 4 + 2 + 1 = 7
        be.extend_from_slice(&5u32.to_be_bytes()); // serial = 5
        // Header fields: REPLY_SERIAL (code 5, sig "u", value 1) = 1+3+4 = 8 bytes
        be.extend_from_slice(&8u32.to_be_bytes());
        be.extend_from_slice(&[FIELD_REPLY_SERIAL, 1, b'u', 0]);
        be.extend_from_slice(&1u32.to_be_bytes());
        // Total header = 24 bytes (already 8-byte aligned). Body = "ok".
        be.extend_from_slice(&2u32.to_be_bytes());
        be.extend_from_slice(b"ok\0");

        let mut be_slice: &[u8] = &be;
        let be_msg = read_message(&mut be_slice).unwrap();
        assert!(!be_msg.little_endian);
        assert_eq!(be_msg.fields.reply_serial, Some(1));
        assert_eq!(be_msg.body_decoder().read_string().unwrap(), "ok");
    }

    #[test]
    fn client_skips_interleaved_signals_and_formats_errors() {
        let dir = std::env::temp_dir().join(format!(
            "arca-dbus-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("bus.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            accept_external_auth(&mut stream).unwrap();

            // 1. Hello
            let hello = read_message(&mut stream).unwrap();
            assert_eq!(hello.fields.member.as_deref(), Some("Hello"));
            let mut body = Encoder::new();
            body.write_string(":1.99");
            write_message(
                &mut stream,
                MESSAGE_METHOD_RETURN,
                0,
                1,
                &HeaderFields {
                    reply_serial: Some(hello.serial),
                    signature: Some("s".into()),
                    ..HeaderFields::default()
                },
                &body.into_bytes(),
            )
            .unwrap();

            // Send an unsolicited NameAcquired signal before the next reply.
            let mut sig_body = Encoder::new();
            sig_body.write_string(":1.99");
            write_message(
                &mut stream,
                MESSAGE_SIGNAL,
                0,
                2,
                &HeaderFields {
                    path: Some("/org/freedesktop/DBus".into()),
                    interface: Some("org.freedesktop.DBus".into()),
                    member: Some("NameAcquired".into()),
                    signature: Some("s".into()),
                    ..HeaderFields::default()
                },
                &sig_body.into_bytes(),
            )
            .unwrap();

            // 2. Ping -> ok
            let ping = read_message(&mut stream).unwrap();
            assert_eq!(ping.fields.member.as_deref(), Some("Ping"));
            write_message(
                &mut stream,
                MESSAGE_METHOD_RETURN,
                0,
                3,
                &HeaderFields {
                    reply_serial: Some(ping.serial),
                    ..HeaderFields::default()
                },
                &[],
            )
            .unwrap();

            // 3. Fail -> ERROR
            let fail = read_message(&mut stream).unwrap();
            let mut err_body = Encoder::new();
            err_body.write_string("Not authorized");
            write_message(
                &mut stream,
                MESSAGE_ERROR,
                0,
                4,
                &HeaderFields {
                    reply_serial: Some(fail.serial),
                    error_name: Some("org.freedesktop.UDisks2.Error.NotAuthorized".into()),
                    signature: Some("s".into()),
                    ..HeaderFields::default()
                },
                &err_body.into_bytes(),
            )
            .unwrap();
        });

        let mut conn = Connection::connect(&sock, Duration::from_secs(5)).unwrap();
        conn.call(
            "org.freedesktop.UDisks2",
            "/org/freedesktop/UDisks2/Manager",
            "org.freedesktop.DBus.Peer",
            "Ping",
            "",
            &[],
            0,
        )
        .unwrap();

        let err = conn
            .call(
                "org.freedesktop.UDisks2",
                "/org/freedesktop/UDisks2/block_devices/sda1",
                "org.freedesktop.UDisks2.Filesystem",
                "Mount",
                "",
                &[],
                0,
            )
            .unwrap_err();
        assert_eq!(
            err,
            "org.freedesktop.UDisks2.Error.NotAuthorized: Not authorized"
        );

        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
