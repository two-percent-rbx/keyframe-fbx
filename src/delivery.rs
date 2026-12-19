//! Downloads an asset's file from Roblox's asset delivery API with the
//! user's own Open Cloud API key, as the asphalt fork does: the key goes to
//! the delivery API alone, which answers with the file's location, and the
//! file is fetched from there without it. The command line's alone: the
//! library never downloads (`docs/mapping.md`, Assets and ids).

use std::{fmt, thread, time::Duration};

pub const DELIVERY_URL: &str = "https://apis.roblox.com/asset-delivery-api/v1/assetId";

/// The environment variable the key is read from without `--api-key`.
pub const API_KEY_VARIABLE: &str = "RBX_FBX_API_KEY";

/// The most bytes a file is read to.
const MOST_BYTES: u64 = 512 * 1024 * 1024;

/// How many times a rate-limited request is made again.
const RATE_LIMIT_TRIES: u32 = 4;

/// The longest a rate limit is waited out at a time.
const LONGEST_WAIT: u64 = 60;

/// For the delivery API's short answer, the whole call.
const TIMEOUT: Duration = Duration::from_secs(60);

/// For a file, each read and the connection, so that a large mesh on a slow
/// link still arrives.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Why an asset wasn't downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// 401 or 403: the key can't download it.
    Forbidden,
    /// 404: no such asset.
    NotFound,
    Failed(String),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forbidden => write!(
                f,
                "the API key can't download it: it needs legacy-asset manage, and access to the \
                 asset"
            ),
            Self::NotFound => write!(f, "Roblox has no such asset"),
            Self::Failed(why) => write!(f, "{why}"),
        }
    }
}

/// Where the command line gets an asset's file.
pub trait Fetch {
    fn fetch(&self, id: u64, key: &str) -> Result<Vec<u8>, FetchError>;
}

/// The asset delivery API.
pub struct Delivery {
    url: String,
    /// For the delivery API, with the key: no redirect is followed, so the
    /// key goes to no other host.
    keyed: ureq::Agent,
    /// For the file's location, without the key.
    open: ureq::Agent,
    /// Whether a file's location must be https; a test's server is http.
    is_https_only: bool,
}

/// Keeps the API key out of the log: ureq-proto logs every byte of a
/// request at trace, `x-api-key` among them, so this drops each trace record
/// of ureq's, whatever `RUST_LOG` asks for. Its debug records leave out
/// headers but a few known to be harmless.
pub struct KeyOut<L>(pub L);

fn is_http_trace(metadata: &log::Metadata) -> bool {
    metadata.level() == log::Level::Trace && metadata.target().starts_with("ureq")
}

impl<L: log::Log> log::Log for KeyOut<L> {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        !is_http_trace(metadata) && self.0.enabled(metadata)
    }

    fn log(&self, record: &log::Record) {
        if !is_http_trace(record.metadata()) {
            self.0.log(record);
        }
    }

    fn flush(&self) {
        self.0.flush();
    }
}

impl Delivery {
    pub fn new() -> Self {
        Self::at(DELIVERY_URL)
    }

    /// The delivery API at `url`.
    pub fn at(url: &str) -> Self {
        Self {
            url: url.trim_end_matches('/').to_owned(),
            keyed: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .timeout_global(Some(TIMEOUT))
                .build()
                .into(),
            open: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_connect(Some(READ_TIMEOUT))
                .timeout_per_read(Some(READ_TIMEOUT))
                .build()
                .into(),
            is_https_only: true,
        }
    }

    /// Takes an http location, as a test's server gives.
    #[cfg(test)]
    fn allowing_http(mut self) -> Self {
        self.is_https_only = false;
        self
    }
}

/// How long a rate-limited response says to wait, or else a backoff.
fn wait_of(headers: &ureq::http::HeaderMap, attempt: u32) -> Duration {
    ["retry-after", "x-ratelimit-reset"]
        .iter()
        .find_map(|name| {
            headers
                .get(*name)?
                .to_str()
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map_or_else(
            || Duration::from_secs(1 << attempt.min(5)),
            |seconds| Duration::from_secs(seconds.min(LONGEST_WAIT)),
        )
}

impl Fetch for Delivery {
    fn fetch(&self, id: u64, key: &str) -> Result<Vec<u8>, FetchError> {
        let failed = |error: ureq::Error| FetchError::Failed(error.to_string());
        let mut attempt = 0;
        let location = loop {
            let mut response = self
                .keyed
                .get(&format!("{}/{id}", self.url))
                .header("x-api-key", key)
                .call()
                .map_err(failed)?;
            match response.status().as_u16() {
                200 => {
                    let text = response
                        .body_mut()
                        .with_config()
                        .limit(1024 * 1024)
                        .read_to_string()
                        .map_err(failed)?;
                    let delivery: serde_json::Value =
                        serde_json::from_str(&text).map_err(|_| {
                            FetchError::Failed("the delivery API's answer isn't JSON".to_owned())
                        })?;
                    match delivery
                        .get("location")
                        .and_then(|location| location.as_str())
                    {
                        Some(location) => break location.to_owned(),
                        None => {
                            return Err(FetchError::Failed(
                                "the delivery API gave no location for it".to_owned(),
                            ));
                        }
                    }
                }
                401 | 403 => return Err(FetchError::Forbidden),
                404 => return Err(FetchError::NotFound),
                429 if attempt + 1 < RATE_LIMIT_TRIES => {
                    thread::sleep(wait_of(response.headers(), attempt));
                    attempt += 1;
                }
                status => {
                    return Err(FetchError::Failed(format!(
                        "the delivery API answered {status}"
                    )));
                }
            }
        };

        let is_https = location
            .parse::<ureq::http::Uri>()
            .is_ok_and(|uri| uri.scheme_str() == Some("https"));
        if self.is_https_only && !is_https {
            return Err(FetchError::Failed(
                "the delivery API gave a location that isn't https".to_owned(),
            ));
        }
        let mut file = self.open.get(&location).call().map_err(failed)?;
        match file.status().as_u16() {
            200 => file
                .body_mut()
                .with_config()
                .limit(MOST_BYTES)
                .read_to_vec()
                .map_err(failed),
            status => Err(FetchError::Failed(format!(
                "its file's location answered {status}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::mpsc,
    };

    /// A request the server was sent: its path and its `x-api-key`.
    type Seen = (String, Option<String>);

    /// A server on a free local port that answers each request by its path
    /// with `answer`, and tells what it was sent.
    fn serve(
        answer: impl Fn(&str, u16) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + 'static,
    ) -> (String, mpsc::Receiver<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                let mut key = None;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("x-api-key")
                    {
                        key = Some(value.trim().to_owned());
                    }
                }
                let (status, headers, body) = answer(&path, port);
                let mut response = format!(
                    "HTTP/1.1 {status} Whatever\r\ncontent-length: {}\r\nconnection: close\r\n",
                    body.len()
                );
                for (name, value) in headers {
                    response.push_str(&format!("{name}: {value}\r\n"));
                }
                response.push_str("\r\n");
                stream.write_all(response.as_bytes()).unwrap();
                stream.write_all(&body).unwrap();
                let _ = sender.send((path, key));
            }
        });
        (format!("http://127.0.0.1:{port}/v1/assetId"), receiver)
    }

    fn location(port: u16, path: &str) -> Vec<u8> {
        format!(r#"{{"location":"http://127.0.0.1:{port}{path}","requestId":"x"}}"#).into_bytes()
    }

    #[test]
    fn a_file_is_fetched_from_its_location_without_the_key() {
        let (url, seen) = serve(|path, port| match path {
            "/v1/assetId/12" => (200, vec![], location(port, "/files/12")),
            "/files/12" => (200, vec![], b"version 2.00\n".to_vec()),
            _ => (500, vec![], vec![]),
        });
        let bytes = Delivery::at(&url)
            .allowing_http()
            .fetch(12, "a key")
            .unwrap();
        assert_eq!(bytes, b"version 2.00\n");
        assert_eq!(
            seen.recv().unwrap(),
            ("/v1/assetId/12".to_owned(), Some("a key".to_owned()))
        );
        assert_eq!(seen.recv().unwrap(), ("/files/12".to_owned(), None));
    }

    #[test]
    fn an_image_is_fetched_byte_for_byte_without_the_key() {
        // A PNG's signature holds a line break and the rest binary bytes.
        let image: Vec<u8> = b"\x89PNG\r\n\x1a\n"
            .iter()
            .copied()
            .chain((0..=255).rev())
            .collect();
        let served = image.clone();
        let (url, seen) = serve(move |path, port| match path {
            "/v1/assetId/40" => (200, vec![], location(port, "/files/40")),
            "/files/40" => (200, vec![], served.clone()),
            _ => (500, vec![], vec![]),
        });
        let bytes = Delivery::at(&url)
            .allowing_http()
            .fetch(40, "a key")
            .unwrap();
        assert_eq!(bytes, image);
        assert_eq!(
            seen.recv().unwrap(),
            ("/v1/assetId/40".to_owned(), Some("a key".to_owned()))
        );
        assert_eq!(seen.recv().unwrap(), ("/files/40".to_owned(), None));
    }

    #[test]
    fn forbidden_missing_and_failed_assets_say_why() {
        let (url, _seen) = serve(|path, _| match path {
            "/v1/assetId/1" => (401, vec![], vec![]),
            "/v1/assetId/2" => (403, vec![], br#"{"errors":[]}"#.to_vec()),
            "/v1/assetId/3" => (404, vec![], vec![]),
            "/v1/assetId/4" => (500, vec![], vec![]),
            "/v1/assetId/5" => (200, vec![], b"{}".to_vec()),
            _ => (500, vec![], vec![]),
        });
        let delivery = Delivery::at(&url).allowing_http();
        assert_eq!(delivery.fetch(1, "key"), Err(FetchError::Forbidden));
        assert_eq!(delivery.fetch(2, "key"), Err(FetchError::Forbidden));
        assert_eq!(delivery.fetch(3, "key"), Err(FetchError::NotFound));
        assert!(matches!(
            delivery.fetch(4, "key"),
            Err(FetchError::Failed(_))
        ));
        assert!(matches!(
            delivery.fetch(5, "key"),
            Err(FetchError::Failed(_))
        ));
    }

    #[test]
    fn a_rate_limit_is_waited_out() {
        let tries = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = tries.clone();
        let (url, _seen) = serve(move |path, port| match path {
            "/v1/assetId/7" if counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 => (
                429,
                vec![("retry-after".to_owned(), "0".to_owned())],
                vec![],
            ),
            "/v1/assetId/7" => (200, vec![], location(port, "/files/7")),
            "/files/7" => (200, vec![], b"mesh".to_vec()),
            _ => (500, vec![], vec![]),
        });
        assert_eq!(
            Delivery::at(&url).allowing_http().fetch(7, "key").unwrap(),
            b"mesh"
        );
        assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn a_rate_limit_is_waited_out_a_minute_at_most() {
        let mut headers = ureq::http::HeaderMap::new();
        assert_eq!(wait_of(&headers, 2), Duration::from_secs(4));
        headers.insert("retry-after", "3".parse().unwrap());
        assert_eq!(wait_of(&headers, 0), Duration::from_secs(3));
        headers.insert("retry-after", "86400".parse().unwrap());
        assert_eq!(wait_of(&headers, 0), Duration::from_secs(LONGEST_WAIT));
    }

    #[test]
    fn a_location_that_isnt_https_is_refused() {
        let (url, seen) = serve(|path, port| match path {
            "/v1/assetId/12" => (200, vec![], location(port, "/files/12")),
            _ => (200, vec![], b"mesh".to_vec()),
        });
        assert_eq!(
            Delivery::at(&url).fetch(12, "key"),
            Err(FetchError::Failed(
                "the delivery API gave a location that isn't https".to_owned()
            ))
        );
        assert_eq!(seen.recv().unwrap().0, "/v1/assetId/12");
        assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
    }

    /// Each record logged by the thread of the test, and the ones `KeyOut`
    /// keeps. The logger is global and the tests run in parallel, so a record
    /// from another test's thread is none of its business.
    struct Capture {
        thread: thread::ThreadId,
        all: std::sync::Mutex<Vec<(String, String)>>,
        kept: KeyOut<Kept>,
    }

    struct Kept(std::sync::Mutex<Vec<String>>);

    impl log::Log for Kept {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            self.0.lock().unwrap().push(record.args().to_string());
        }

        fn flush(&self) {}
    }

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }

        fn log(&self, record: &log::Record) {
            if thread::current().id() != self.thread {
                return;
            }
            self.all
                .lock()
                .unwrap()
                .push((record.target().to_owned(), record.args().to_string()));
            self.kept.log(record);
        }

        fn flush(&self) {}
    }

    /// The bytes of ureq-proto's trace rows, each `0102 0304 ... ascii`.
    fn bytes_of_rows<'a>(rows: impl Iterator<Item = &'a String>) -> String {
        rows.map(|row| {
            row.get(..40)
                .unwrap_or_default()
                .replace([' ', '-'], "")
                .to_ascii_lowercase()
        })
        .collect()
    }

    fn hex(text: &str) -> String {
        text.bytes().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn the_key_is_never_logged_even_at_trace() {
        let capture: &'static Capture = Box::leak(Box::new(Capture {
            thread: thread::current().id(),
            all: std::sync::Mutex::new(Vec::new()),
            kept: KeyOut(Kept(std::sync::Mutex::new(Vec::new()))),
        }));
        log::set_logger(capture).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
        let (url, _seen) = serve(|path, port| match path {
            "/v1/assetId/12" => (200, vec![], location(port, "/files/12")),
            _ => (200, vec![], b"mesh".to_vec()),
        });
        let key = "SECRETKEYabcdefghijklmnopqrstuvwxyz0123456789";
        Delivery::at(&url).allowing_http().fetch(12, key).unwrap();
        log::set_max_level(log::LevelFilter::Off);

        // ureq-proto does write the request's bytes out at trace, the key
        // among them, so the test would see it.
        let all = capture.all.lock().unwrap();
        let rows = all
            .iter()
            .filter(|(target, _)| target.starts_with("ureq_proto"))
            .map(|(_, message)| message);
        assert!(bytes_of_rows(rows).contains(&hex(key)));

        let kept = capture.kept.0.0.lock().unwrap();
        assert!(!kept.is_empty(), "ureq's debug records are kept");
        assert!(!kept.iter().any(|message| message.contains(key)));
        assert!(!bytes_of_rows(kept.iter()).contains(&hex(key)));
        assert!(!kept.concat().contains(&hex(key)));
    }

    #[test]
    fn a_redirect_from_the_delivery_api_is_not_followed_with_the_key() {
        let (url, seen) = serve(|path, port| match path {
            "/v1/assetId/9" => (
                302,
                vec![(
                    "location".to_owned(),
                    format!("http://127.0.0.1:{port}/elsewhere"),
                )],
                vec![],
            ),
            _ => (200, vec![], vec![]),
        });
        assert!(matches!(
            Delivery::at(&url).allowing_http().fetch(9, "key"),
            Err(FetchError::Failed(_))
        ));
        assert_eq!(seen.recv().unwrap().0, "/v1/assetId/9");
        assert!(seen.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
