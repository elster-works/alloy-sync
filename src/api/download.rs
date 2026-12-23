//! V1 owner catalogue and original MP4 transport. A playback URL may return
//! a trimmed cut. Only the authenticated original endpoint is suitable here.
use super::{Access, Api, checked, get_json};
use crate::recent::{Clip, Status};
use anyhow::{Context, Result, ensure};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use std::{
    io::{Read, Write},
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct Original {
    pub id: Uuid,
    pub size: u64,
    pub clip: Clip,
    pub updated: OffsetDateTime,
}

// Keep the exact server timestamp, including fractional seconds, to feed
// back as the inclusive updatedSince cursor.
fn timestamp<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(OffsetDateTime, String), D::Error> {
    let raw = String::deserialize(d)?;
    let at = OffsetDateTime::parse(&raw, &Rfc3339).map_err(serde::de::Error::custom)?;
    Ok((at, raw))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    author_id: String,
    media_kind: String,
    source_content_type: Option<String>,
    source_size_bytes: Option<u64>,
    #[serde(deserialize_with = "timestamp")]
    updated_at: (OffsetDateTime, String),
    #[serde(flatten)]
    clip: Clip,
}

impl Item {
    fn original(self, owner: &str) -> Result<Option<Original>> {
        ensure!(
            self.author_id == owner,
            "Funkbild returned a different account’s clip"
        );
        if self.media_kind != "video"
            || self.clip.status != Status::Ready
            || self.source_content_type.as_deref() != Some("video/mp4")
        {
            return Ok(None);
        }
        // V1 permits a null or zero size. One unavailable source should
        // never prevent us from listing the rest of the library.
        let Some(size) = self.source_size_bytes.filter(|&n| n > 0) else {
            return Ok(None);
        };
        Ok(Some(Original {
            id: Uuid::parse_str(&self.id)?,
            size,
            clip: self.clip,
            updated: self.updated_at.0,
        }))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    items: Vec<Item>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    next_cursor: Option<String>,
}

pub struct Originals {
    pub items: Vec<Original>,
    pub next: Option<String>,
    pub newest: Option<(OffsetDateTime, String)>,
}

impl Api {
    fn require_read(&self) -> Result<()> {
        ensure!(
            self.access == Access::TwoWay,
            "Turn on two-way sync to download clips"
        );
        Ok(())
    }

    pub fn originals(
        &self,
        owner: &str,
        since: Option<&str>,
        cursor: Option<&str>,
    ) -> Result<Originals> {
        self.require_read()?;
        let mut req = self
            .get("/me/clips")
            .timeout(Duration::from_secs(15))
            .query(&[("media", "video"), ("status", "ready"), ("limit", "50")]);
        if let Some(since) = since {
            req = req.query(&[("updatedSince", since)]);
        }
        if let Some(cursor) = cursor {
            req = req.query(&[("cursor", cursor)]);
        }
        let page: Page =
            serde_json::from_value(get_json(req)?).context("Invalid Funkbild clip list")?;
        let mut newest = None;
        let mut items = Vec::new();
        for item in page.items {
            if newest.as_ref().is_none_or(|last| &item.updated_at > last) {
                newest = Some(item.updated_at.clone());
            }
            if let Some(original) = item.original(owner)? {
                items.push(original);
            }
        }
        Ok(Originals {
            items,
            next: page.next_cursor,
            newest,
        })
    }

    // Always check ownership, including for restores from locally cached history.
    pub fn original(&self, owner: &str, id: &str) -> Result<Original> {
        self.require_read()?;
        let id = Uuid::parse_str(id)?;
        let item: Item = serde_json::from_value(get_json(
            self.get(&format!("/clips/{id}"))
                .timeout(Duration::from_secs(10)),
        )?)?;
        let source = item
            .original(owner)?
            .context("The original isn’t ready to download")?;
        ensure!(source.id == id, "Unexpected clip ID");
        Ok(source)
    }

    pub fn download(
        &self,
        source: &Original,
        output: &mut impl Write,
        mut progress: impl FnMut(u64, f64) -> Result<()>,
    ) -> Result<()> {
        self.require_read()?;
        let path = format!("/clips/{}/media/original", source.id);
        let mut done = 0;
        let mut tag = None;
        let mut buffer = vec![0; 128 * 1024];
        let start = Instant::now();
        // Never join ranges from different originals. A replaced source or a
        // server ignoring If-Range causes the temporary file to be discarded.
        for attempt in 0..=2 {
            progress(done, 0.)?;
            // Use the blocking client's read timeout. A per-request deadline
            // would also cap the entire transfer, even on a healthy slow link.
            let mut req = self.get(&path);
            if let Some(ref etag) = tag {
                req = req
                    .header(header::RANGE, format!("bytes={done}-"))
                    .header(header::IF_RANGE, etag);
            }
            let mut response = checked(req.send()?)?;
            let headers = response.headers();
            let etag = headers
                .get(header::ETAG)
                .filter(|v| v.as_bytes().starts_with(b"\"") && v.as_bytes().ends_with(b"\""));
            let mime = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next());
            ensure!(
                mime == Some("video/mp4") && response.content_length() == Some(source.size - done),
                "Funkbild returned an unexpected original type or size"
            );
            if let Some(ref previous) = tag {
                let range = format!("bytes {done}-{}/{}", source.size - 1, source.size);
                ensure!(
                    response.status() == StatusCode::PARTIAL_CONTENT
                        && etag == Some(previous)
                        && headers
                            .get(header::CONTENT_RANGE)
                            .is_some_and(|v| v == range.as_str()),
                    "Original changed during download"
                );
            } else {
                ensure!(response.status() == StatusCode::OK, "Incomplete original");
                tag = etag.cloned();
            }
            let mut last = Instant::now();
            let before = done;
            while done < source.size {
                let n = match response.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                output
                    .write_all(&buffer[..n])
                    .context("Couldn’t save the original")?;
                done += n as u64;
                if last.elapsed() >= Duration::from_millis(200) || done == source.size {
                    last = Instant::now();
                    progress(done, done as f64 / start.elapsed().as_secs_f64().max(0.001))?;
                }
            }
            if done == source.size {
                return Ok(());
            }
            ensure!(
                attempt < 2 && done > before && tag.is_some(),
                "Original download interrupted"
            );
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests;
