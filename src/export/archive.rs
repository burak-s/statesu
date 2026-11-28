use std::fs::File;
use std::io::{Seek, Write};

use futures_util::TryStreamExt;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::error::Error;
use crate::ids::valid_slug;

use super::internal;
use super::repo::{ExportPost, Records, Snapshot};
use super::service::ExportKind;

/// Called on a blocking worker. Each row is written as it is read, not after
/// materializing a whole content quota. The snapshot never spans a download.
pub(super) async fn build(
    mut snapshot: Snapshot,
    kind: ExportKind,
    limit: usize,
    exported_at: i64,
) -> Result<(File, u64), Error> {
    let file = tempfile::tempfile().map_err(internal)?;
    let mut archive = Archive {
        zip: ZipWriter::new(file),
        remaining: limit,
    };
    let full = match kind {
        ExportKind::Posts => false,
        ExportKind::Account {
            profile,
            email_verified_at,
        } => {
            archive.json("manifest.json", &serde_json::json!({
                "format_version": 1,
                "exported_at": exported_at,
                "timestamp_format": "unix_seconds_utc",
                "included": ["account.json", "access.json", "blogs.json", "posts/", "media.json"],
                "includes_retained_soft_deleted_posts": true,
                "excluded": ["authentication and storage credentials", "media file bytes", "provider logs and backups", "external files"]
            }))?;
            archive.json("account.json", &serde_json::json!({
                "id": profile.id, "email": profile.email, "email_verified_at": email_verified_at,
            }))?;
            for (name, records) in [
                ("access.json", Records::Access),
                ("blogs.json", Records::Blogs),
                ("media.json", Records::Media),
            ] {
                archive.start(name)?;
                archive.write(b"[")?;
                let rows = snapshot.records(records);
                futures_util::pin_mut!(rows);
                let mut delimiter = false;
                while let Some(row) = rows.try_next().await.map_err(internal)? {
                    if delimiter {
                        archive.write(b",")?;
                    }
                    archive.write(b"\n")?;
                    archive.write(row.as_bytes())?;
                    delimiter = true;
                }
                archive.write(b"\n]\n")?;
            }
            true
        }
    };

    {
        let posts = snapshot.posts(full);
        futures_util::pin_mut!(posts);
        while let Some(post) = posts.try_next().await.map_err(internal)? {
            archive.post(post, full)?;
        }
    }
    drop(snapshot);
    let mut file = archive.zip.finish().map_err(internal)?;
    let size = file.metadata().map_err(internal)?.len();
    file.rewind().map_err(internal)?;
    Ok((file, size))
}

struct Archive {
    zip: ZipWriter<File>,
    remaining: usize,
}

impl Archive {
    fn start(&mut self, name: &str) -> Result<(), Error> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(1));
        self.zip.start_file(name, options).map_err(internal)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or(Error::ExportTooLarge)?;
        self.zip.write_all(bytes).map_err(internal)
    }

    fn json(&mut self, name: &str, value: &serde_json::Value) -> Result<(), Error> {
        self.start(name)?;
        self.write(&serde_json::to_vec_pretty(value).map_err(internal)?)?;
        self.write(b"\n")
    }

    fn post(&mut self, post: ExportPost, full: bool) -> Result<(), Error> {
        if !valid_slug(&post.blog_slug) || !valid_slug(&post.slug) {
            return Err(internal(std::io::Error::other("invalid export slug")));
        }
        let directory = if full { "posts/" } else { "" };
        self.start(&format!("{directory}{}/{}.md", post.blog_slug, post.slug))?;
        // JSON-quoted strings are also YAML scalars, including numeric slugs.
        let mut header = format!(
            "---\ntitle: {}\nslug: {}\nstatus: {}\ncreated_at: {}\nupdated_at: {}\npublished_at: {}\n",
            serde_json::to_string(&post.title).map_err(internal)?,
            serde_json::to_string(&post.slug).map_err(internal)?,
            post.status,
            post.created_at,
            post.updated_at,
            serde_json::to_string(&post.published_at).map_err(internal)?,
        );
        use std::fmt::Write as _;
        if let Some(scheduled_at) = post.scheduled_at {
            writeln!(header, "scheduled_at: {scheduled_at}").map_err(internal)?;
        }
        if full {
            writeln!(
                header,
                "id: {}\ndeleted_at: {}",
                post.id,
                serde_json::to_string(&post.deleted_at).map_err(internal)?,
            )
            .map_err(internal)?;
        }
        self.write(header.as_bytes())?;
        self.write(b"---\n")?;
        self.write(post.content_markdown.as_bytes())
    }
}
