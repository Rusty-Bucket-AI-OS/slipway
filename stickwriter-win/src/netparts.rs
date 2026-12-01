// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! **A download's address and answer, read portably**: the WinHTTP layer splits the address with [`https_url`], asks with
//! [`range_header`], and reads the answer with [`answer`] (200 is the whole body, 206 the range that was asked for).

/// An `https://` address, split for WinHTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsUrl {
    /// The host name.
    pub host: String,
    /// The port (443 unless the address names one).
    pub port: u16,
    /// The path and query, starting with `/`.
    pub path: String,
}

/// Splits an `https://` address. Anything else is refused: the stick writer only downloads over HTTPS.
///
/// # Errors
/// A plain sentence when the address is not HTTPS or is malformed.
pub fn https_url(url: &str) -> Result<HttpsUrl, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("only HTTPS addresses are downloaded, not \"{url}\""))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.contains('@') {
        return Err(format!(
            "the address \"{url}\" carries a user name, which is not allowed"
        ));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|&p| p != 0)
                .ok_or_else(|| format!("the address \"{url}\" has a bad port"))?;
            (host, port)
        }
        None => (authority, 443),
    };
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    if !valid {
        return Err(format!("the address \"{url}\" has a bad host name"));
    }
    Ok(HttpsUrl {
        host: host.to_ascii_lowercase(),
        port,
        path: path.to_string(),
    })
}

/// The header asking for the rest of a file from byte `from` (`None` from 0: the whole file).
pub fn range_header(from: u64) -> Option<String> {
    (from > 0).then(|| format!("Range: bytes={from}-"))
}

/// What an answer means for the download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The whole file's size, when the server said it.
    pub total: Option<u64>,
    /// Whether the body starts at the byte asked for (206); otherwise it is the whole file from byte 0.
    pub ranged: bool,
}

/// Reads an answer: its status, `Content-Length` and `Content-Range` (when present) and the byte that was asked for.
///
/// # Errors
/// The status, when it is neither 200 nor a 206 starting at `from`.
pub fn answer(
    status: u16,
    content_length: Option<u64>,
    content_range: Option<&str>,
    from: u64,
) -> Result<Answer, u16> {
    match status {
        200 => Ok(Answer {
            total: content_length,
            ranged: false,
        }),
        206 => {
            let (start, total) = content_range.and_then(parse_content_range).ok_or(status)?;
            if start != from {
                return Err(status);
            }
            Ok(Answer {
                total: total.or_else(|| content_length.and_then(|len| len.checked_add(from))),
                ranged: true,
            })
        }
        other => Err(other),
    }
}

/// Reads `bytes START-END/TOTAL` (TOTAL may be `*`): the start, and the total when known.
pub fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    if end < start {
        return None;
    }
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse::<u64>().ok().filter(|&t| t > end)?),
    };
    Some((start, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_update_server_address() {
        let url = https_url("https://updates.rustybucket.ai/rusty-bucket/index.rbidx").unwrap();
        assert_eq!(
            url,
            HttpsUrl {
                host: "updates.rustybucket.ai".into(),
                port: 443,
                path: "/rusty-bucket/index.rbidx".into()
            }
        );
        let url = https_url("https://Example.com:8443").unwrap();
        assert_eq!(
            (url.host.as_str(), url.port, url.path.as_str()),
            ("example.com", 8443, "/")
        );
    }

    #[test]
    fn refuses_plain_http_and_odd_addresses() {
        for bad in [
            "http://updates.rustybucket.ai/x",
            "ftp://x/y",
            "https:///x",
            "https://a:0/x",
            "https://a:99999/x",
            "https://user@a/x",
            "https://a b/x",
        ] {
            assert!(https_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_range_only_when_resuming() {
        assert_eq!(range_header(0), None);
        assert_eq!(range_header(4096).as_deref(), Some("Range: bytes=4096-"));
    }

    #[test]
    fn a_whole_body_is_not_ranged() {
        assert_eq!(
            answer(200, Some(10), None, 0),
            Ok(Answer {
                total: Some(10),
                ranged: false
            })
        );
        assert_eq!(
            answer(200, Some(10), None, 4),
            Ok(Answer {
                total: Some(10),
                ranged: false
            }),
            "a server that ignores the range sends it all from 0"
        );
    }

    #[test]
    fn a_partial_body_from_the_asked_byte_is_ranged() {
        assert_eq!(
            answer(206, Some(6), Some("bytes 4-9/10"), 4),
            Ok(Answer {
                total: Some(10),
                ranged: true
            })
        );
        assert_eq!(
            answer(206, Some(6), Some("bytes 4-9/*"), 4),
            Ok(Answer {
                total: Some(10),
                ranged: true
            }),
            "an unknown total comes from the length"
        );
        assert_eq!(
            answer(206, None, Some("bytes 5-9/10"), 4),
            Err(206),
            "the wrong start"
        );
        assert_eq!(answer(206, None, None, 4), Err(206), "no range given");
    }

    #[test]
    fn other_statuses_are_errors() {
        assert_eq!(answer(404, None, None, 0), Err(404));
        assert_eq!(answer(416, None, None, 9), Err(416));
        assert_eq!(answer(500, None, None, 0), Err(500));
    }

    #[test]
    fn content_ranges() {
        assert_eq!(parse_content_range("bytes 0-0/1"), Some((0, Some(1))));
        assert_eq!(parse_content_range("bytes 9-4/10"), None);
        assert_eq!(
            parse_content_range("bytes 0-9/9"),
            None,
            "the total is past the end"
        );
        assert_eq!(parse_content_range("items 0-9/10"), None);
    }
}
