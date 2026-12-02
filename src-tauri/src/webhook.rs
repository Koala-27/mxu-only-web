use reqwest::{blocking::Client, header, Method, Url};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::Read;
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT_SECONDS: u64 = 15;
const RETRY_DELAY: Duration = Duration::from_secs(2);

struct RequestLimits {
    timeout: Duration,
    attempts: u32,
}

impl RequestLimits {
    fn new(timeout_seconds: u64, attempts: u32) -> Result<Self, &'static str> {
        if !(1..=120).contains(&timeout_seconds) {
            return Err("request timeout must be between 1 and 120 seconds");
        }
        if !(1..=10).contains(&attempts) {
            return Err("maximum attempts must be between 1 and 10");
        }
        Ok(Self {
            timeout: Duration::from_secs(timeout_seconds),
            attempts,
        })
    }

    fn send_until_stopped(
        &self,
        stopping: impl Fn() -> bool,
        mut send: impl FnMut() -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let mut attempt = 1;
        loop {
            if stopping() {
                return Err("task is stopping");
            }
            let result = send();
            if result.is_ok() || attempt == self.attempts {
                return result;
            }
            let retry_at = Instant::now() + RETRY_DELAY;
            while !stopping() {
                let remaining = retry_at.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(200)));
            }
            attempt += 1;
        }
    }
}

fn http_url(value: &str) -> Result<Url, &'static str> {
    let url = Url::parse(value.trim()).map_err(|_| "invalid URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("expected an HTTP(S) URL without userinfo");
    }
    Ok(url)
}

fn client(timeout: Duration, redirects: bool) -> Result<Client, &'static str> {
    Client::builder()
        .timeout(timeout)
        .redirect(if redirects {
            reqwest::redirect::Policy::default()
        } else {
            reqwest::redirect::Policy::none()
        })
        .build()
        .map_err(|_| "HTTP client setup failed")
}

#[derive(Deserialize)]
struct CustomRequest {
    url: String,
    method: Option<String>,
    #[serde(default)]
    headers: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    continue_on_error: bool,
    timeout_seconds: Option<u64>,
    max_attempts: Option<u32>,
}

pub(crate) fn send_custom(parameters: &str) -> Result<(), &'static str> {
    let fields: CustomRequest =
        serde_json::from_str(parameters).map_err(|_| "invalid parameters")?;
    let continue_on_error = fields.continue_on_error;
    match send_custom_request(fields) {
        Ok(()) => {
            log::info!("[MXU_WEBHOOK] Request completed");
            Ok(())
        }
        Err(error) if continue_on_error => {
            log::warn!("[MXU_WEBHOOK] {error}; continuing as configured");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn send_custom_request(fields: CustomRequest) -> Result<(), &'static str> {
    let url = http_url(&fields.url)?;
    let limits = RequestLimits::new(
        fields.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS),
        fields.max_attempts.unwrap_or(1),
    )?;
    let legacy = fields.method.is_none() && fields.headers.is_empty() && fields.body.is_empty();
    let method = match fields.method.as_deref().unwrap_or("GET") {
        "GET" => Method::GET,
        "POST" => Method::POST,
        _ => return Err("only GET and POST are supported"),
    };
    let headers: BTreeMap<String, String> = if fields.headers.trim().is_empty() {
        BTreeMap::new()
    } else {
        serde_json::from_str(&fields.headers).map_err(|_| "invalid headers JSON object")?
    };
    let mut parsed = header::HeaderMap::new();
    for (name, value) in headers {
        let name = header::HeaderName::from_bytes(name.as_bytes()).map_err(|_| "invalid header")?;
        let mut value = header::HeaderValue::from_str(&value).map_err(|_| "invalid header")?;
        value.set_sensitive(true);
        parsed.insert(name, value);
    }
    let client = client(limits.timeout, legacy)?;
    if method == Method::POST && !parsed.contains_key(header::CONTENT_TYPE) {
        parsed.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
    }
    limits.send_until_stopped(
        || false,
        || {
            let mut request = client
                .request(method.clone(), url.clone())
                .headers(parsed.clone());
            if method == Method::POST {
                request = request.body(fields.body.clone());
            }
            let response = request.send().map_err(|_| "HTTP request failed")?;
            (response.status().is_success() || legacy)
                .then_some(())
                .ok_or("HTTP request was rejected")
        },
    )
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum AutoAction {
    Start,
    End,
}

#[derive(Deserialize)]
struct AutoRequest {
    action: AutoAction,
    url: String,
    #[serde(default)]
    token: String,
    #[serde(default)]
    continue_on_error: bool,
    timeout_seconds: Option<u64>,
    max_attempts: Option<u32>,
}

pub(crate) fn send_auto(parameters: &str, stopping: impl Fn() -> bool) -> Result<(), &'static str> {
    let request: AutoRequest =
        serde_json::from_str(parameters).map_err(|_| "invalid Auto Webhook parameters")?;
    match request.send(&stopping) {
        Ok(()) => {
            log::info!("[MXU_AUTO_WEBHOOK] Action acknowledged");
            Ok(())
        }
        Err(_) if stopping() => Err("task is stopping"),
        Err(error) if request.continue_on_error => {
            log::warn!("[MXU_AUTO_WEBHOOK] {error}; continuing as configured");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

impl AutoRequest {
    fn send(&self, stopping: &impl Fn() -> bool) -> Result<(), &'static str> {
        #[derive(Deserialize)]
        struct Acknowledgement {
            accepted: bool,
        }

        let url = http_url(&self.url)?;
        let token = if self.token.is_empty() {
            None
        } else {
            super::commands::log_secrets::register(std::slice::from_ref(&self.token));
            let mut value =
                header::HeaderValue::from_str(&self.token).map_err(|_| "invalid WebhookToken")?;
            value.set_sensitive(true);
            Some(value)
        };
        let limits = RequestLimits::new(
            self.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS),
            self.max_attempts.unwrap_or(3),
        )?;
        let client = client(limits.timeout, false)?;
        let event_id = sentry::types::random_uuid().simple().to_string();
        limits.send_until_stopped(stopping, || {
            let mut request = client
                .post(url.clone())
                .header("X-Webhook-Event-Id", &event_id)
                .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
                .json(&serde_json::json!({ "action": self.action }));
            if let Some(token) = &token {
                request = request.header("X-Webhook-Token", token.clone());
            }
            let response = request.send().map_err(|_| "HTTP request failed")?;
            (response.status().is_success()
                && serde_json::from_reader::<_, Acknowledgement>(response.take(16 * 1024))
                    .is_ok_and(|ack| ack.accepted))
            .then_some(())
            .ok_or("MaaEnd webhook acknowledgement was not received")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn server(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (Url, std::thread::JoinHandle<Vec<(String, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!(
            "http://{}/webhook/maaend",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let worker = std::thread::spawn(move || {
            responses.into_iter().map(|(status, body)| {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&mut socket);
                let mut request = String::new();
                while !request.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut request).unwrap() > 0);
                }
                let len = request.to_ascii_lowercase().lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|n| n.trim().parse().ok()).unwrap_or(0);
                let mut payload = vec![0; len];
                reader.read_exact(&mut payload).unwrap();
                write!(socket, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                (request.to_ascii_lowercase(), String::from_utf8(payload).unwrap())
            }).collect()
        });
        (url, worker)
    }

    fn event_id(headers: &str) -> &str {
        headers
            .lines()
            .find_map(|line| line.strip_prefix("x-webhook-event-id: "))
            .unwrap()
    }

    #[test]
    fn auto_webhook_sends_independent_actions_and_keeps_retry_event_id() {
        let (url, worker) = server(vec![
            ("200 OK", r#"{"accepted":false}"#),
            ("200 OK", r#"{"accepted":true}"#),
            ("200 OK", r#"{"accepted":true}"#),
        ]);
        // End can run by itself, including before a start.
        for (action, max_attempts) in [("end", 2), ("start", 1)] {
            let parameters = serde_json::json!({
                "action": action, "url": url.as_str(), "token": "fixture-token",
                "timeout_seconds": 2, "max_attempts": max_attempts,
            });
            send_auto(&parameters.to_string(), || false).unwrap();
        }
        let requests = worker.join().unwrap();
        for (headers, body) in &requests[..2] {
            assert!(headers.starts_with("post /webhook/maaend "));
            assert!(headers.contains("x-webhook-token: fixture-token"));
            assert_eq!(body, r#"{"action":"end"}"#);
        }
        assert_eq!(event_id(&requests[0].0), event_id(&requests[1].0));
        assert_ne!(event_id(&requests[1].0), event_id(&requests[2].0));
        assert_eq!(requests[2].1, r#"{"action":"start"}"#);
    }

    #[test]
    fn auto_webhook_honors_failure_policy_without_sending_a_paired_event() {
        let (url, worker) = server(vec![
            ("200 OK", r#"{"accepted":false}"#),
            ("200 OK", r#"{"accepted":false}"#),
        ]);
        for allow in [false, true] {
            let parameters = serde_json::json!({
                "action": "start", "url": url.as_str(), "max_attempts": 1, "timeout_seconds": 2,
                "continue_on_error": allow,
            });
            assert_eq!(send_auto(&parameters.to_string(), || false).is_ok(), allow);
        }
        for (headers, body) in worker.join().unwrap() {
            assert!(!headers.contains("x-webhook-token"));
            assert_eq!(body, r#"{"action":"start"}"#);
        }
    }

    #[test]
    fn stop_during_retry_delay_prevents_a_second_attempt() {
        let stopping = std::cell::Cell::new(false);
        let limits = RequestLimits::new(2, 3).unwrap();
        let mut attempts = 0;
        let result = limits.send_until_stopped(
            || stopping.get(),
            || {
                attempts += 1;
                stopping.set(true);
                Err("request failed")
            },
        );
        assert_eq!(result, Err("task is stopping"));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn custom_webhook_retries_after_the_configured_request_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (_unanswered, _) = listener.accept().unwrap();
            let (mut second, _) = listener.accept().unwrap();
            second
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            let mut reader = BufReader::new(&mut second);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut request).unwrap() > 0);
            }
            second
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let parameters = serde_json::json!({
            "url": url, "method": "GET", "timeout_seconds": 1, "max_attempts": 2,
        });
        send_custom(&parameters.to_string()).unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn generic_post_sends_custom_headers_and_respects_failure_policy() {
        let (url, worker) = server(vec![("403 Forbidden", ""), ("403 Forbidden", "")]);
        for allow in [false, true] {
            let parameters = serde_json::json!({
                "url": url.as_str(), "method": "POST", "headers": r#"{"X-Example":"fixture"}"#,
                "body": r#"{"message":"hello"}"#, "continue_on_error": allow,
            });
            assert_eq!(send_custom(&parameters.to_string()).is_ok(), allow);
        }
        for (headers, body) in worker.join().unwrap() {
            assert!(headers.contains("x-example: fixture"));
            assert!(headers.contains("content-type: application/json"));
            assert_eq!(body, r#"{"message":"hello"}"#);
        }
        assert!(send_custom(r#"{"url":"file:///secret","method":"GET"}"#).is_err());
    }
}
