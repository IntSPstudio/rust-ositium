use super::images::Photo;
use super::{extract, Article};
use crate::Result;
use reqwest::{blocking::Client, header, redirect, Url};
use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

const LIMIT: u64 = 5 * 1024 * 1024;
const INVALID: &str = "Enter a public HTTPS article URL without credentials or a custom port.";

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..=0x3fff).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(0x3ff0..=0x3fff).contains(&a)
        }
    }
}

fn domain(url: &Url) -> Result<&str> {
    let host = url.domain().ok_or(INVALID)?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !host.trim_end_matches('.').contains('.')
        || host.trim_end_matches('.').ends_with(".local")
        || url.as_str().len() > 8192
    {
        return Err(INVALID.into());
    }
    Ok(host)
}

fn decode(data: &[u8], mime: &str) -> String {
    let encoding = mime
        .split(';')
        .skip(1)
        .find_map(|part| {
            let (key, value) = part.split_once('=')?;
            if !key.trim().eq_ignore_ascii_case("charset") {
                return None;
            }
            encoding_rs::Encoding::for_label(value.trim().trim_matches('"').as_bytes())
        })
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(data).0.into_owned()
}

fn download(original: &Url, accept: &str) -> Result<(Url, String, Vec<u8>)> {
    let mut url = original.clone();
    let deadline = Instant::now() + Duration::from_secs(25);
    for _ in 0..=5 {
        // Check each destination and pin the approved DNS result for this connection.
        let host = domain(&url)?;
        let addresses: Vec<_> = (host, 443)
            .to_socket_addrs()
            .map_err(|_| "Could not find the news website.")?
            .collect();
        if addresses.is_empty() || !addresses.iter().all(|a| public_ip(a.ip())) {
            return Err(INVALID.into());
        }
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or("Download timed out.")?;
        let client = Client::builder()
            .user_agent("Ositium/0.1 (personal article archive)")
            .redirect(redirect::Policy::none())
            .https_only(true)
            .no_proxy()
            .resolve_to_addrs(host, &addresses)
            .timeout(remaining)
            .connect_timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Could not initialize the HTTPS connection.")?;
        let response = client
            .get(url.clone())
            .header(header::ACCEPT, accept)
            .send()
            .map_err(|_| "Could not fetch the article. Check the URL and network connection.")?;
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or("Invalid redirect.")?;
            url = url.join(location).map_err(|_| "Invalid redirect.")?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!(
                "The website returned {}. Only publicly accessible articles can be read.",
                response.status()
            ));
        }
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !accept
            .split(", ")
            .any(|s| s == mime.split(';').next().unwrap_or_default().trim())
        {
            return Err("Unsupported content type.".into());
        }
        let mut bytes = vec![];
        response
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Download interrupted.")?;
        if bytes.len() as u64 > LIMIT {
            return Err("Download exceeds 5 MiB.".into());
        }
        return Ok((url, mime, bytes));
    }
    Err("Too many redirects.".into())
}

pub fn fetch(input: &str) -> Result<Article> {
    let original = Url::parse(input.trim()).map_err(|_| INVALID)?;
    let (url, mime, bytes) = download(&original, "text/html, application/xhtml+xml")?;
    extract::parse(&decode(&bytes, &mime), &url, &original)
}

pub fn photo(input: &str) -> Result<Photo> {
    let url = Url::parse(input).map_err(|_| INVALID)?;
    let (_, mime, bytes) = download(
        &url,
        "image/jpeg, image/png, image/webp, image/avif, image/gif",
    )?;
    let mime = mime.split(';').next().unwrap().trim();
    if bytes.is_empty() {
        return Err("Empty image.".into());
    }
    Ok(Photo {
        mime: mime.into(),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires OSITIUM_TEST_ARTICLE_URL for a public Iltalehti article with photos"]
    fn iltalehti_article() {
        let url = std::env::var("OSITIUM_TEST_ARTICLE_URL")
            .expect("Set OSITIUM_TEST_ARTICLE_URL to a public Iltalehti article with photos");
        let url = Url::parse(url.trim()).expect("Invalid test URL");
        assert!(matches!(
            url.host_str(),
            Some("www.iltalehti.fi" | "iltalehti.fi")
        ));
        let md = fetch(url.as_str()).unwrap().markdown;
        let sources: Vec<_> = md
            .split("[Image source](<")
            .skip(1)
            .filter_map(|s| s.split_once(">)").map(|(src, _)| src))
            .collect();
        assert!(!sources.is_empty());
        assert_eq!(md.matches("![").count(), sources.len());
        assert!(!md.contains("/30x0/"));
        assert!(md.contains("**Author:** ") && !md.contains("Not listed"));
        assert!(md.contains("**Published:** ") && md.contains("## Article information"));
        assert!(md.contains("**Section:** ") && md.contains(url.as_str()));
        assert!(md.contains("**Source:** ") && md.contains("**Language:** "));
        for src in sources {
            assert!(src.starts_with("https://img.ilcdn.fi/"));
            assert!(photo(src).unwrap().uri().starts_with("data:image/"));
        }
    }
    #[test]
    #[ignore = "Requires a network connection to the Rust release blog"]
    fn public_article() {
        let url = "https://blog.rust-lang.org/2015/05/15/Rust-1.0/";
        let article = fetch(url).unwrap();
        assert!(article.title.contains("Rust"));
        assert!(article.markdown.len() > 1000);
        assert!(article.markdown.contains("## Article information"));
        assert!(article.markdown.contains(url));
    }

    #[test]
    fn checks_urls_and_resolved_destinations() {
        for s in [
            "http://example.org",
            "https://127.0.0.1",
            "https://user@example.org",
            "https://example.org:9000",
            "file:///test",
        ] {
            assert!(domain(&Url::parse(s).unwrap()).is_err());
        }
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "::1",
            "fc00::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()));
        }
        assert!(public_ip("93.184.216.34".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
    }
}
