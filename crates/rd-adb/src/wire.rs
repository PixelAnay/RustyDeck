//! Framing for the adb host protocol: `%04x` length prefix plus payload, `OKAY`/`FAIL` status.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::AdbError;

/// Largest length-prefixed payload we accept (the prefix allows 64 KiB at most).
const MAX_PAYLOAD: usize = 0xffff;

pub fn encode_request(service: &str) -> Result<Vec<u8>, AdbError> {
    if service.len() > MAX_PAYLOAD {
        return Err(AdbError::InvalidArgument("request too long".into()));
    }
    let mut v = format!("{:04x}", service.len()).into_bytes();
    v.extend_from_slice(service.as_bytes());
    Ok(v)
}

pub async fn send_request<W: AsyncWrite + Unpin>(w: &mut W, service: &str) -> Result<(), AdbError> {
    w.write_all(&encode_request(service)?).await?;
    w.flush().await?;
    Ok(())
}

async fn read_exact_or_disconnect<R: AsyncRead + Unpin>(
    r: &mut R,
    buf: &mut [u8],
) -> Result<(), AdbError> {
    match r.read_exact(buf).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Err(AdbError::Disconnected),
        Err(e) => Err(e.into()),
    }
}

fn parse_len(b: [u8; 4]) -> Result<usize, AdbError> {
    std::str::from_utf8(&b)
        .ok()
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .ok_or_else(|| AdbError::Protocol(format!("bad length prefix {b:?}")))
}

/// Read a length-prefixed payload.
pub async fn read_payload<R: AsyncRead + Unpin>(r: &mut R) -> Result<Vec<u8>, AdbError> {
    let mut len = [0u8; 4];
    read_exact_or_disconnect(r, &mut len).await?;
    let n = parse_len(len)?;
    let mut buf = vec![0u8; n];
    read_exact_or_disconnect(r, &mut buf).await?;
    Ok(buf)
}

/// Read `OKAY` or `FAIL <len><message>`.
pub async fn read_status<R: AsyncRead + Unpin>(r: &mut R) -> Result<(), AdbError> {
    let mut s = [0u8; 4];
    read_exact_or_disconnect(r, &mut s).await?;
    match &s {
        b"OKAY" => Ok(()),
        b"FAIL" => {
            let msg = read_payload(r).await?;
            Err(AdbError::Fail(String::from_utf8_lossy(&msg).into_owned()))
        }
        other => Err(AdbError::Protocol(format!("unexpected status {other:?}"))),
    }
}

/// After the first `OKAY`, some services send a second status or close at once. Treat
/// close/silence as success and a late `FAIL` as an error.
pub async fn read_optional_status<R: AsyncRead + Unpin>(
    r: &mut R,
    wait: Duration,
) -> Result<(), AdbError> {
    let mut s = [0u8; 4];
    match tokio::time::timeout(wait, r.read_exact(&mut s)).await {
        Err(_) => Ok(()),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(()),
        Ok(Err(e)) => Err(e.into()),
        Ok(Ok(_)) => match &s {
            b"OKAY" => Ok(()),
            b"FAIL" => {
                let msg = read_payload(r).await?;
                Err(AdbError::Fail(String::from_utf8_lossy(&msg).into_owned()))
            }
            other => Err(AdbError::Protocol(format!("unexpected status {other:?}"))),
        },
    }
}

/// Read until EOF but keep at most `cap` bytes. Returns `(bytes, truncated)`.
pub async fn read_capped<R: AsyncRead + Unpin>(
    r: &mut R,
    cap: usize,
) -> Result<(Vec<u8>, bool), AdbError> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut truncated = false;
    loop {
        let n = r.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        let room = cap.saturating_sub(out.len());
        if n > room {
            truncated = true;
        }
        out.extend_from_slice(&chunk[..n.min(room)]);
    }
    Ok((out, truncated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_length_prefix() {
        assert_eq!(encode_request("host:version").unwrap(), b"000chost:version");
    }

    #[tokio::test]
    async fn status_and_payload() {
        let mut ok: &[u8] = b"OKAY";
        assert!(read_status(&mut ok).await.is_ok());
        let mut fail: &[u8] = b"FAIL0005nope!";
        assert!(matches!(read_status(&mut fail).await, Err(AdbError::Fail(m)) if m == "nope!"));
        let mut junk: &[u8] = b"WHAT";
        assert!(matches!(
            read_status(&mut junk).await,
            Err(AdbError::Protocol(_))
        ));
        let mut p: &[u8] = b"0003abcREST";
        assert_eq!(read_payload(&mut p).await.unwrap(), b"abc");
        let mut short: &[u8] = b"0009abc";
        assert!(matches!(
            read_payload(&mut short).await,
            Err(AdbError::Disconnected)
        ));
        let mut bad: &[u8] = b"zzzz";
        assert!(matches!(
            read_payload(&mut bad).await,
            Err(AdbError::Protocol(_))
        ));
    }

    #[tokio::test]
    async fn capped_read_truncates() {
        let data = vec![7u8; 10_000];
        let mut r: &[u8] = &data;
        let (out, t) = read_capped(&mut r, 100).await.unwrap();
        assert_eq!(out.len(), 100);
        assert!(t);
        let mut r: &[u8] = &data[..50];
        let (out, t) = read_capped(&mut r, 100).await.unwrap();
        assert_eq!((out.len(), t), (50, false));
    }
}
