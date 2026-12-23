use memc::protocol::*;
use std::io::{self, Write};

pub fn send(out: &mut impl Write, msg: &ServerMessage) -> io::Result<()> {
    serde_json::to_writer(&mut *out, msg)?;
    out.write_all(b"\n")?;
    out.flush()
}

pub fn send_response(
    out: &mut impl Write,
    id: u64,
    body: ResponseBody,
) -> io::Result<()> {
    let msg = ServerMessage::Response { id, body };
    send(out, &msg)
}

pub fn send_ok_response(
    out: &mut impl Write,
    id: u64,
    data: ResponseData,
) -> io::Result<()> {
    send_response(out, id, ResponseBody::ok(data))
}

pub fn send_err_response(
    out: &mut impl Write,
    id: u64,
    error: impl Into<String>,
) -> io::Result<()> {
    send_response(out, id, ResponseBody::err(error))
}

pub fn send_error(out: &mut impl Write, message: String) -> io::Result<()> {
    let msg = ServerMessage::Error { message };
    send(out, &msg)
}

pub fn command_stream<'a, R: io::BufRead>(
    in_: &'a mut R,
) -> serde_json::StreamDeserializer<
    'a,
    serde_json::de::IoRead<&'a mut R>,
    Request,
> {
    serde_json::Deserializer::from_reader(in_).into_iter::<Request>()
}
