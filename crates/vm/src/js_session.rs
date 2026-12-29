//! Host-only, temporary script cookies. This jar never imports OS browser data.
#[derive(Default)]
pub(crate) struct Session {
    cookies: Vec<Cookie>,
}

struct Cookie {
    origin: String,
    path: String,
    name: String,
    value: String,
    expires: Option<std::time::Instant>,
}

fn parts(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-:".contains(&c))
    {
        return None;
    }
    let path = rest[host.len()..].split(['?', '#']).next()?;
    Some((host, if path.is_empty() { "/" } else { path }))
}

impl Session {
    pub fn store(&mut self, url: &str, assignments: &[String]) {
        let Some((origin, path)) = parts(url) else {
            return;
        };
        let now = std::time::Instant::now();
        for assignment in assignments {
            if assignment.len() > 4096 || assignment.chars().any(char::is_control) {
                continue;
            }
            let mut fields = assignment.split(';').map(str::trim);
            let Some((name, value)) = fields.next().and_then(|f| f.split_once('=')) else {
                continue;
            };
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_graphic() && !b"\"\\,".contains(&b))
            {
                continue;
            }
            let mut cookie_path =
                path.rsplit_once('/')
                    .map_or("/", |(p, _)| if p.is_empty() { "/" } else { p });
            let mut age = None;
            let mut allowed = true;
            for field in fields {
                let (k, v) = field.split_once('=').unwrap_or((field, ""));
                match k.to_ascii_lowercase().as_str() {
                    "domain" => {
                        let domain = v.trim_start_matches('.');
                        let host = origin.split(':').next().unwrap_or("");
                        allowed &= host == domain || host.ends_with(&format!(".{domain}"));
                    }
                    "path" if v.starts_with('/') => cookie_path = v,
                    "max-age" => age = v.parse::<i64>().ok(),
                    "httponly" => allowed = false,
                    _ => {}
                }
            }
            if !allowed {
                continue;
            }
            self.cookies
                .retain(|c| !(c.origin == origin && c.name == name && c.path == cookie_path));
            if age.is_some_and(|s| s <= 0) || self.cookies.len() >= 64 {
                continue;
            }
            let expires =
                age.and_then(|s| now.checked_add(std::time::Duration::from_secs(s as u64)));
            self.cookies.push(Cookie {
                origin: origin.into(),
                path: cookie_path.into(),
                name: name.into(),
                value: value.into(),
                expires,
            });
        }
    }

    pub fn header(&self, url: &str) -> String {
        let Some((host, path)) = parts(url) else {
            return String::new();
        };
        let mut pairs = Vec::new();
        let mut size = 0;
        for c in &self.cookies {
            if c.origin != host || c.expires.is_some_and(|t| t <= std::time::Instant::now()) {
                continue;
            }
            let Some(tail) = path.strip_prefix(&c.path) else {
                continue;
            };
            if !tail.is_empty() && !c.path.ends_with('/') && !tail.starts_with('/') {
                continue;
            }
            size += c.name.len() + c.value.len() + 3;
            if size > 8192 {
                break;
            }
            pairs.push(format!("{}={}", c.name, c.value));
        }
        pairs.join("; ")
    }
}
#[test]
fn isolates_session() {
    let mut jar = Session::default();
    let url = "https://www.example.org/docs/page";
    jar.store(
        url,
        &[
            "a=1; Domain=.example.org".into(),
            "bad=1\r\nx".into(),
            "b=2; Domain=other.org".into(),
        ],
    );
    assert_eq!(jar.header(url), "a=1");
    for other in [
        "http://www.example.org/docs/page",
        "https://www.example.org/docset",
        "https://other.example.org/docs/",
    ] {
        assert_eq!(jar.header(other), "");
    }
    jar.store(url, &["a=1; Max-Age=0".into()]);
    assert_eq!(jar.header(url), "");
}
