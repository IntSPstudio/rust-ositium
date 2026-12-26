use super::Article;
use crate::Result;
use dom_query::{Document, Selection};
use reqwest::Url;
use serde_json::Value;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn field(value: &Value) -> String {
    match value {
        Value::String(s) => clean(s),
        Value::Object(_) => field(&value["name"]),
        Value::Array(values) => values
            .iter()
            .map(field)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn article_node(value: &Value) -> Option<&Value> {
    if let Some(items) = value.as_array() {
        return items.iter().find_map(article_node);
    }
    let kind = field(&value["@type"]);
    if kind.contains("Article") || kind.contains("BlogPosting") {
        return Some(value);
    }
    ["@graph", "mainEntity"]
        .iter()
        .find_map(|k| value.get(k).and_then(article_node))
}

fn first(values: &[String]) -> String {
    values
        .iter()
        .find(|s| !s.is_empty())
        .cloned()
        .unwrap_or_default()
}

fn link(base: &Url, raw: &str) -> Option<String> {
    if raw.trim().is_empty() {
        return None;
    }
    let url = base.join(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.to_string())
}

// Some publishers render the first photo twice and defer all remaining <img>
// elements. ImageObject metadata still identifies each photo in reading order.
fn image_blocks(root: &Selection<'_>, url: &Url) -> Vec<(String, String)> {
    let mut replacements = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let prefix = uuid::Uuid::new_v4().simple().to_string();
    for block in root
        .select(".article-image, [itemtype$='/ImageObject'], picture, img")
        .iter()
    {
        let photo = if block.is("img") {
            block.clone()
        } else {
            block.select_single("img:not(.image-preview)")
        };
        // A replaced parent has detached its original children.
        if block.nodes()[0]
            .ancestors_it(None)
            .any(|n| n.is("picture, .article-image, [itemtype$='/ImageObject']"))
        {
            continue;
        }
        let meta = block.select_single("meta[itemprop=contentUrl], meta[itemprop=url]");
        let mut src = meta.attr("content").and_then(|s| link(url, &s));
        if src.is_none() {
            for key in ["data-src", "data-original", "data-lazy-src", "src"] {
                src = photo.attr(key).and_then(|s| link(url, &s));
                if src.is_some() {
                    break;
                }
            }
        }
        if src.is_none() {
            let source = block.select_single("source[srcset], source[data-srcset]");
            let sizes = photo
                .attr("data-srcset")
                .or_else(|| photo.attr("srcset"))
                .or_else(|| source.attr("srcset"))
                .or_else(|| source.attr("data-srcset"));
            if let Some(set) = sizes {
                src = set
                    .split(',')
                    .rev()
                    .find_map(|s| link(url, s.split_whitespace().next()?));
            }
        }
        let Some(src) = src else { continue };
        if !seen.insert(src.clone()) {
            block.remove();
            continue;
        }
        let description = first(&[
            clean(&block.select_single(".caption-text").text()),
            clean(
                &block
                    .select_single("meta[itemprop=description]")
                    .attr_or("content", ""),
            ),
        ]);
        let credit = clean(
            &block
                .select_single(".media-source, [itemprop=creditText]")
                .text(),
        );
        let alt = first(&[
            clean(&photo.attr_or("alt", "")),
            description.clone(),
            "Photo".into(),
        ])
        .replace(['[', ']', '\\'], " ");
        let caption = [description, credit]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" — ");
        let marker = format!("PHOTO{prefix}X{}END", replacements.len());
        let mut md = format!("\n\n![{alt}](<{src}>)\n\n");
        if !caption.is_empty() {
            md.push_str(&format!("*{caption}* · "));
        }
        md.push_str(&format!("[Image source](<{src}>)\n\n"));
        block.replace_with_html(format!("<span>{marker}</span>"));
        replacements.push((marker, md));
    }
    replacements
}

pub fn parse(html: &str, url: &Url, original: &Url) -> Result<Article> {
    let doc = Document::from(html);
    let ld = doc
        .select("script[type='application/ld+json']")
        .iter()
        .find_map(|s| {
            let v = serde_json::from_str::<Value>(&s.text()).ok()?;
            article_node(&v).cloned()
        })
        .unwrap_or_default();
    let attr = |selector: &str, key: &str| clean(&doc.select_single(selector).attr_or(key, ""));
    let meta = |selector: &str| attr(selector, "content");
    let text = |selector: &str| clean(&doc.select_single(selector).text());
    let title = first(&[
        text("article h1"),
        field(&ld["headline"]),
        meta("meta[property='og:title']"),
        text("h1"),
        text("title"),
    ]);
    if title.is_empty() {
        return Err("No article title found. Check the link.".into());
    }
    let byline = doc
        .select("meta[name=author]")
        .iter()
        .map(|n| clean(&n.attr_or("content", "")))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let author = first(&[
        field(&ld["author"]),
        byline,
        doc.select(".author-name")
            .iter()
            .map(|n| clean(&n.text()))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        text("[rel=author], [itemprop=author], .byline, .author"),
        meta("meta[property='article:author']"),
        "Not listed".into(),
    ]);
    let publisher = first(&[
        meta("meta[property='og:site_name']"),
        field(&ld["publisher"]),
        meta("[itemprop=publisher] meta[itemprop=name]"),
        if matches!(url.host_str(), Some("www.iltalehti.fi" | "iltalehti.fi")) {
            "Iltalehti".into()
        } else {
            String::new()
        },
        url.host_str().unwrap_or_default().into(),
    ]);
    let published = first(&[
        field(&ld["datePublished"]),
        meta("meta[property='article:published_time'], meta[itemprop=datePublished]"),
        meta("meta[name=created]"),
        attr(
            "time[itemprop=datePublished], article time[datetime]",
            "datetime",
        ),
        "Not listed".into(),
    ]);
    let modified = first(&[
        field(&ld["dateModified"]),
        meta("meta[property='article:modified_time'], meta[itemprop=dateModified]"),
        attr("time[itemprop=dateModified]", "datetime"),
    ]);
    let section = first(&[
        field(&ld["articleSection"]),
        meta("meta[property='article:section']"),
        text("article .breadcrumb"),
    ]);
    let keywords = first(&[field(&ld["keywords"]), meta("meta[name=keywords]")]);
    let language = first(&[
        attr("html", "lang"),
        field(&ld["inLanguage"]),
        meta("meta[itemprop=inLanguage]"),
        meta("meta[property='og:locale']"),
    ]);
    let canonical = link(
        url,
        &first(&[
            attr("link[rel=canonical]", "href"),
            meta("meta[property='og:url']"),
        ]),
    );
    let saved = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|_| "Could not read the current time.")?;

    // Convert only the public document. Structured data supplies attribution, never hidden body text.
    doc.select("script, style, form, nav, noscript, template, iframe, svg, button, [hidden], [aria-hidden=true], [role=navigation], .advertisement, .share-buttons, .related-articles, .comments, .newsletter, body > footer, aside:not(article aside)").remove();
    let specific =
        doc.select_single("[itemprop=articleBody], .article-body, .article__body, .entry-content");
    let mut article = doc.select_single("article:has(h1)");
    if article.is_empty() {
        article = doc.select_single("article");
    }
    let main = doc.select_single("main, [role=main]");
    let mut warning = None;
    let root = if article.exists()
        && (article
            .select("[itemprop=articleBody], .article-body, .article__body, .entry-content")
            .exists()
            || specific.is_empty())
    {
        article
    } else if specific.exists() {
        specific
    } else if main.exists() {
        main
    } else {
        warning = Some("The article area was not identified. Check for unrelated text.".into());
        doc.select_single("body")
    };
    if root.is_empty() {
        return Err("No readable article found.".into());
    }
    root.select("h1, [rel=author], .byline, .author, .article-authors, .article-time, .breadcrumb, .related-articles-list, .article-go-to-comments, .ad-article, footer, [role=complementary], [itemprop=logo], [itemprop=publisher], .author-image, .image-preview")
        .remove();
    let images = image_blocks(&root, url);
    root.select("img, video, audio, source").remove();
    for anchor in root.select("a").iter() {
        if let Some(href) = link(url, &anchor.attr_or("href", "")) {
            anchor.set_attr("href", &href);
        } else {
            anchor.rename("span");
        }
    }
    let mut body = root.nodes()[0].md(None).to_string();
    for (marker, image) in images {
        body = body.replacen(&marker, &image, 1);
    }
    let body = body.trim();
    if body.is_empty() {
        return Err(
            "No readable article text. The page may require JavaScript or a subscription.".into(),
        );
    }
    if body.chars().count() < 350 || ld["isAccessibleForFree"] == false {
        warning = Some(
            "This may be only part of the article. Compare it with the original before saving."
                .into(),
        );
    }
    let mut markdown = format!("# {title}\n\n{body}\n\n");
    markdown.push_str("---\n\n## Article information\n\n");
    for (label, value) in [
        ("Source", publisher),
        ("Author", author),
        ("Published", published),
        ("Updated", modified),
        ("Section", section),
        ("Keywords", keywords),
        ("Language", language),
        ("Archived (UTC)", saved),
    ] {
        if !value.is_empty() {
            markdown.push_str(&format!("- **{label}:** {value}\n"));
        }
    }
    markdown.push_str(&format!("- **Original URL:** <{original}>\n"));
    if original != url {
        markdown.push_str(&format!("- **Retrieved from:** <{url}>\n"));
    }
    if let Some(canonical) = canonical.filter(|s| s != url.as_str() && s != original.as_str()) {
        markdown.push_str(&format!("- **Canonical URL:** <{canonical}>\n"));
    }
    if markdown.chars().count() > 1_000_000 {
        return Err("Article is longer than 1,000,000 characters.".into());
    }
    Ok(Article {
        draft: uuid::Uuid::new_v4().to_string(),
        title: title.chars().take(255).collect(),
        markdown,
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_objects_and_deferred_photos_keep_their_position() {
        let url = Url::parse("https://www.iltalehti.fi/example").unwrap();
        let html = r#"<html lang="fi"><head><meta name="created" content="2026-01-08"></head>
        <body><article><a class="breadcrumb">Cars</a><h1>Review</h1>
        <div class="article-description">Introduction.</div>
        <div class="article-image"><img class="image-preview" src="/30.jpg"><img src="/920.jpg">
        <meta itemprop="url" content="/920.jpg"><span class="caption-text">Main photo</span>
        <span class="media-source">Reporter</span></div>
        <div class="article-authors"><div class="author"><img src="/avatar.jpg"><div class="author-name">Ada</div>
        <div class="article-time">Yesterday</div></div></div>
        <div class="article-body"><p>First paragraph.</p>
        <div class="article-image"><div class="article-image-container"></div>
        <meta itemprop="url" content="/car.jpg"><meta itemprop="description" content="Side view"></div>
        <p>Last paragraph.</p></div>
        <div itemprop="publisher"><div itemprop="logo" itemtype="http://schema.org/ImageObject">
        <meta itemprop="url" content="/logo.jpg"></div></div>
        <div class="related-articles-list">Other headlines</div></article></body></html>"#;
        let content = parse(html, &url, &url).unwrap().markdown;
        assert_eq!(content.matches("![").count(), 2, "{content}");
        for expected in [
            "Cars",
            "Main photo",
            "Reporter",
            "Side view",
            "**Author:** Ada\n",
            "2026-01-08",
        ] {
            assert!(content.contains(expected), "{content}");
        }
        for unwanted in [
            "avatar.jpg",
            "30.jpg",
            "Yesterday",
            "Other headlines",
            "PHOTO",
        ] {
            assert!(!content.contains(unwanted), "{content}");
        }
        assert!(content.find("First paragraph").unwrap() < content.find("car.jpg").unwrap());
        assert!(content.find("car.jpg").unwrap() < content.find("Last paragraph").unwrap());
    }
    #[test]
    fn article_and_attribution() {
        let url = Url::parse("https://example.org/news/1").unwrap();
        let html = r#"<html lang="en"><head><meta property="og:site_name" content="Daily">
        <script type="application/ld+json">{"@graph":[{"@type":"NewsArticle","author":[{"name":"Anna"},{"name":"Bo"}],"datePublished":"2025-01-02","dateModified":"2025-01-03","articleSection":"Science","articleBody":"Hidden text"}]}</script></head>
        <body><nav>Menu</nav><article><h1>New &amp; old</h1><p>Lead</p><div class="article-body">
        <h2>Section one</h2><p>Story <a href="/news/2">related</a>.</p><figure><img src="/a.jpg"><figcaption>Photo credit</figcaption></figure>
        <p>Last paragraph.</p><script>external()</script></div></article></body></html>"#;
        let result = parse(html, &url, &url).unwrap();
        let md = result.markdown;
        assert!(md.starts_with("# New & old"));
        for val in [
            "Lead",
            "Section one",
            "Story",
            "https://example.org/news/2",
            "Photo credit",
            "Last paragraph.",
            "https://example.org/a.jpg",
            "Anna, Bo",
            "Daily",
            "Science",
            "2025-01-02",
            "2025-01-03",
            "Archived (UTC)",
            url.as_str(),
        ] {
            assert!(md.contains(val), "{val} missing: {md}");
        }
        for val in ["Menu", "external()", "Hidden text"] {
            assert!(!md.contains(val));
        }
        assert!(md.find("Last paragraph").unwrap() < md.find("## Article information").unwrap());
    }
    #[test]
    fn missing_metadata_and_empty_body() {
        let url = Url::parse("https://example.org/").unwrap();
        let html = "<title>Story</title><article><p>Short lead.</p></article>";
        let result = parse(html, &url, &url).unwrap();
        assert!(result.markdown.contains("Not listed"));
        assert!(result.warning.is_some());
        assert!(parse("<title>Story</title><article></article>", &url, &url).is_err());
    }
}
