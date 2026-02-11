use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use std::io::Cursor;
use std::path::Path;

use crate::config::Credential;
use crate::wsse;

const FOTOLIFE_POST_URL: &str = "https://f.hatena.ne.jp/atom/post";
const FOTOLIFE_FEED_URL: &str = "https://f.hatena.ne.jp/atom/feed";

pub struct FotolifeClient {
    client: reqwest::Client,
    rt: tokio::runtime::Runtime,
    credential: Credential,
}

pub struct UploadResult {
    pub image_url: String,
    pub syntax: String,
}

impl FotolifeClient {
    pub fn new(credential: Credential) -> Self {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to build runtime");
        let client = {
            let _guard = rt.enter();
            reqwest::Client::builder()
                .tcp_nodelay(true)
                .build()
                .expect("Failed to build HTTP client")
        };
        Self {
            client,
            rt,
            credential,
        }
    }

    fn wsse_header(&self) -> String {
        wsse::generate(&self.credential.username, &self.credential.password)
    }

    pub fn upload(
        &self,
        path: &Path,
        title: Option<&str>,
        folder: Option<&str>,
    ) -> Result<UploadResult> {
        let data = std::fs::read(path)
            .with_context(|| format!("Failed to read file: {}", path.display()))?;
        let encoded = BASE64.encode(&data);
        let content_type = mime_from_ext(path);
        let title = title.unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("untitled")
        });

        let xml = build_post_xml(title, &encoded, content_type, folder)?;
        let url = FOTOLIFE_POST_URL.to_string();

        let body = self.rt.block_on(async {
            let resp = self
                .client
                .post(&url)
                .header("X-WSSE", self.wsse_header())
                .header("Content-Type", "application/xml")
                .body(xml)
                .send()
                .await
                .map_err(|e| map_error(e, "upload image"))?;

            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!(
                    "Failed to upload image: HTTP {} — {}",
                    status.as_u16(),
                    body
                );
            }

            resp.text().await.context("Failed to read response body")
        })?;

        parse_upload_response(&body)
    }

    pub fn list(&self) -> Result<Vec<FotolifeEntry>> {
        let url = FOTOLIFE_FEED_URL;

        let body = self.rt.block_on(async {
            let resp = self
                .client
                .get(url)
                .header("X-WSSE", self.wsse_header())
                .header("Accept", "application/xml")
                .send()
                .await
                .map_err(|e| map_error(e, "list images"))?;

            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!("Failed to list images: HTTP {} — {}", status.as_u16(), body);
            }

            resp.text().await.context("Failed to read response body")
        })?;

        parse_feed(&body)
    }

    pub fn delete(&self, edit_url: &str) -> Result<()> {
        self.rt.block_on(async {
            let resp = self
                .client
                .delete(edit_url)
                .header("X-WSSE", self.wsse_header())
                .send()
                .await
                .map_err(|e| map_error(e, "delete image"))?;

            let status = resp.status();
            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                anyhow::bail!(
                    "Failed to delete image: HTTP {} — {}",
                    status.as_u16(),
                    body
                );
            }

            Ok(())
        })
    }
}

fn map_error(err: reqwest::Error, action: &str) -> anyhow::Error {
    if let Some(status) = err.status() {
        let msg = match status.as_u16() {
            401 => "authentication failed (check username/password)",
            403 => "forbidden (check permissions)",
            404 => "not found",
            _ => "server error",
        };
        anyhow::anyhow!("Failed to {}: HTTP {} — {}", action, status.as_u16(), msg)
    } else {
        anyhow::anyhow!("Failed to {}: {}", action, err)
    }
}

fn mime_from_ext(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "image/png",
    }
}

fn build_post_xml(
    title: &str,
    encoded_data: &str,
    content_type: &str,
    folder: Option<&str>,
) -> Result<String> {
    let mut writer = Writer::new(Cursor::new(Vec::new()));

    let mut entry = BytesStart::new("entry");
    entry.push_attribute(("xmlns", "http://purl.org/atom/ns#"));
    writer.write_event(Event::Start(entry))?;

    // <title>
    writer.write_event(Event::Start(BytesStart::new("title")))?;
    writer.write_event(Event::Text(BytesText::new(title)))?;
    writer.write_event(Event::End(BytesEnd::new("title")))?;

    // <content mode="base64" type="image/png">...</content>
    let mut content = BytesStart::new("content");
    content.push_attribute(("mode", "base64"));
    content.push_attribute(("type", content_type));
    writer.write_event(Event::Start(content))?;
    writer.write_event(Event::Text(BytesText::new(encoded_data)))?;
    writer.write_event(Event::End(BytesEnd::new("content")))?;

    // <dc:subject>folder</dc:subject>
    if let Some(folder) = folder {
        writer.write_event(Event::Start(BytesStart::new("dc:subject")))?;
        writer.write_event(Event::Text(BytesText::new(folder)))?;
        writer.write_event(Event::End(BytesEnd::new("dc:subject")))?;
    }

    writer.write_event(Event::End(BytesEnd::new("entry")))?;

    let xml = String::from_utf8(writer.into_inner().into_inner())?;
    Ok(xml)
}

#[derive(Debug)]
pub struct FotolifeEntry {
    pub title: String,
    pub image_url: String,
    pub edit_url: String,
    pub issued: String,
}

fn parse_upload_response(xml: &str) -> Result<UploadResult> {
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    let mut image_url = String::new();
    let mut syntax = String::new();
    let mut current_tag = String::new();
    let mut in_hatena_syntax = false;

    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                current_tag = name.clone();
                if name == "hatena:syntax" {
                    in_hatena_syntax = true;
                }
            }
            Event::Text(e) => {
                let text = e.unescape()?.to_string();
                if current_tag == "hatena:imageurl" {
                    image_url = text;
                } else if in_hatena_syntax {
                    syntax = text;
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "hatena:syntax" {
                    in_hatena_syntax = false;
                }
                current_tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }

    if image_url.is_empty() {
        anyhow::bail!("No image URL found in response");
    }

    Ok(UploadResult { image_url, syntax })
}

fn parse_feed(xml: &str) -> Result<Vec<FotolifeEntry>> {
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    let mut entries = Vec::new();
    let mut in_entry = false;
    let mut current_tag = String::new();
    let mut title = String::new();
    let mut image_url = String::new();
    let mut edit_url = String::new();
    let mut issued = String::new();

    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "entry" {
                    in_entry = true;
                    title.clear();
                    image_url.clear();
                    edit_url.clear();
                    issued.clear();
                }
                current_tag = name;
            }
            Event::Empty(e) if in_entry => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "link" {
                    let mut rel = String::new();
                    let mut href = String::new();
                    for attr in e.attributes().flatten() {
                        match attr.key.as_ref() {
                            b"rel" => rel = String::from_utf8_lossy(&attr.value).to_string(),
                            b"href" => href = String::from_utf8_lossy(&attr.value).to_string(),
                            _ => {}
                        }
                    }
                    if rel == "service.edit" {
                        edit_url = href;
                    }
                }
            }
            Event::Text(e) if in_entry => {
                let text = e.unescape()?.to_string();
                match current_tag.as_str() {
                    "title" => title = text,
                    "hatena:imageurl" => image_url = text,
                    "issued" => issued = text,
                    _ => {}
                }
            }
            Event::End(e) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "entry" && in_entry {
                    entries.push(FotolifeEntry {
                        title: title.clone(),
                        image_url: image_url.clone(),
                        edit_url: edit_url.clone(),
                        issued: issued.clone(),
                    });
                    in_entry = false;
                }
                current_tag.clear();
            }
            Event::Eof => break,
            _ => {}
        }
    }

    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mime_from_ext() {
        assert_eq!(mime_from_ext(Path::new("photo.png")), "image/png");
        assert_eq!(mime_from_ext(Path::new("photo.jpg")), "image/jpeg");
        assert_eq!(mime_from_ext(Path::new("photo.jpeg")), "image/jpeg");
        assert_eq!(mime_from_ext(Path::new("photo.gif")), "image/gif");
        assert_eq!(mime_from_ext(Path::new("photo.bmp")), "image/bmp");
        assert_eq!(mime_from_ext(Path::new("photo.PNG")), "image/png");
        assert_eq!(mime_from_ext(Path::new("noext")), "image/png");
    }

    #[test]
    fn test_build_post_xml() {
        let xml = build_post_xml("test title", "AQID", "image/png", None).unwrap();
        assert!(xml.contains("<title>test title</title>"));
        assert!(xml.contains(r#"<content mode="base64" type="image/png">AQID</content>"#));
        assert!(!xml.contains("dc:subject"));
    }

    #[test]
    fn test_build_post_xml_with_folder() {
        let xml = build_post_xml("title", "AQID", "image/png", Some("blog")).unwrap();
        assert!(xml.contains("<dc:subject>blog</dc:subject>"));
    }

    #[test]
    fn test_parse_upload_response() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<entry xmlns="http://purl.org/atom/ns#">
  <title>test</title>
  <link rel="edit" type="application/atom+xml" href="https://f.hatena.ne.jp/atom/edit/12345"/>
  <hatena:imageurl>https://cdn-ak.f.st-hatena.com/images/fotolife/u/user/20250101/20250101120000.png</hatena:imageurl>
  <hatena:syntax>[f:id:user:20250101120000p:image]</hatena:syntax>
</entry>"#;

        let result = parse_upload_response(xml).unwrap();
        assert!(result.image_url.contains("cdn-ak.f.st-hatena.com"));
        assert!(result.syntax.contains("[f:id:"));
    }

    #[test]
    fn test_parse_feed() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://purl.org/atom/ns#">
  <title>Photos</title>
  <entry>
    <title>photo1</title>
    <link rel="service.edit" type="application/x.atom+xml" href="https://f.hatena.ne.jp/atom/edit/111" title="photo1" />
    <hatena:imageurl>https://cdn-ak.f.st-hatena.com/images/fotolife/u/user/111.png</hatena:imageurl>
    <issued>2025-01-01T00:00:00</issued>
  </entry>
  <entry>
    <title>photo2</title>
    <link rel="service.edit" type="application/x.atom+xml" href="https://f.hatena.ne.jp/atom/edit/222" title="photo2" />
    <hatena:imageurl>https://cdn-ak.f.st-hatena.com/images/fotolife/u/user/222.png</hatena:imageurl>
    <issued>2025-01-02T00:00:00</issued>
  </entry>
</feed>"#;

        let entries = parse_feed(xml).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].title, "photo1");
        assert_eq!(entries[1].title, "photo2");
        assert!(entries[0].edit_url.contains("111"));
        assert!(entries[1].image_url.contains("222"));
    }

    #[test]
    fn test_parse_upload_response_no_url() {
        let xml = r#"<entry xmlns="http://purl.org/atom/ns#"><title>test</title></entry>"#;
        assert!(parse_upload_response(xml).is_err());
    }
}
