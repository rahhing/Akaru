use std::io::SeekFrom;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};

use crate::TorrentError;

const HEADER_BYTES: u64 = 64 * 1024;
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_HEADERS: usize = 4096;
const EBML: u64 = 0x1a45_dfa3;
const SEGMENT: u64 = 0x1853_8067;
const CUES: u64 = 0x1c53_bb6b;
const SEEK_HEAD: u64 = 0x114d_9b74;
const SEEK: u64 = 0x4dbb;
const SEEK_ID: u64 = 0x53ab;
const SEEK_POSITION: u64 = 0x53ac;

pub(crate) async fn await_index(
    reader: &mut (impl AsyncRead + AsyncSeek + Unpin),
    len: u64,
) -> Result<(), TorrentError> {
    let mut header = [0; 8];

    reader.read_exact(&mut header).await?;
    read_payload(reader, len.min(HEADER_BYTES) - 8).await?;
    reader.seek(SeekFrom::Start(0)).await?;

    if header[..4] == 0x1a45_dfa3_u32.to_be_bytes() {
        return matroska(reader, len).await;
    }

    match &header[4..] {
        b"ftyp" | b"moov" | b"free" | b"wide" | b"mdat" => iso_bmff(reader, len).await,
        _ => Err(TorrentError::Container),
    }
}

async fn read_payload(
    reader: &mut (impl AsyncRead + Unpin),
    mut remaining: u64,
) -> Result<(), TorrentError> {
    let mut buffer = vec![0; 64 * 1024];

    while remaining > 0 {
        let read = remaining.min(buffer.len() as u64) as usize;

        reader.read_exact(&mut buffer[..read]).await?;
        remaining -= read as u64;
    }

    Ok(())
}

async fn read_index(
    reader: &mut (impl AsyncRead + Unpin),
    length: u64,
    container: &'static str,
) -> Result<(), TorrentError> {
    if length == 0 || length > MAX_INDEX_BYTES {
        return Err(TorrentError::Index(container));
    }

    read_payload(reader, length).await
}

async fn iso_bmff(
    reader: &mut (impl AsyncRead + AsyncSeek + Unpin),
    len: u64,
) -> Result<(), TorrentError> {
    let mut offset = 0;

    for _ in 0..MAX_HEADERS {
        if len - offset < 8 {
            break;
        }

        reader.seek(SeekFrom::Start(offset)).await?;

        let size = reader.read_u32().await?;
        let mut atom = [0; 4];

        reader.read_exact(&mut atom).await?;

        let (size, header) = match size {
            0 => (len - offset, 8),
            1 if len - offset >= 16 => (reader.read_u64().await?, 16),
            size => (u64::from(size), 8),
        };

        if size < header || size > len - offset {
            break;
        }

        if &atom == b"moov" {
            return read_index(reader, size - header, "MP4").await;
        }

        offset += size;
    }

    Err(TorrentError::Index("MP4"))
}

struct Element {
    id: u64,
    body: u64,
    end: Option<u64>,
}

async fn vint(
    reader: &mut (impl AsyncRead + Unpin),
    left: u64,
    is_id: bool,
) -> Result<(u64, u64), TorrentError> {
    if left == 0 {
        return Err(TorrentError::Index("Matroska"));
    }

    let first = reader.read_u8().await?;
    let width = first.leading_zeros() + 1;

    if u64::from(width) > left || width > if is_id { 4 } else { 8 } {
        return Err(TorrentError::Index("Matroska"));
    }

    let prefix = if is_id {
        first
    } else {
        first & ((0xff_u16 >> width) as u8)
    };
    let mut value = u64::from(prefix);

    for _ in 1..width {
        value = (value << 8) | u64::from(reader.read_u8().await?);
    }

    Ok((value, u64::from(width)))
}

async fn element(
    reader: &mut (impl AsyncRead + AsyncSeek + Unpin),
    offset: u64,
    limit: u64,
) -> Result<Element, TorrentError> {
    reader.seek(SeekFrom::Start(offset)).await?;

    let (id, id_bytes) = vint(reader, limit - offset, true).await?;
    let (size, size_bytes) = vint(reader, limit - offset - id_bytes, false).await?;

    let body = offset + id_bytes + size_bytes;
    let end = if size == (1 << (size_bytes * 7)) - 1 {
        None
    } else if size <= limit - body {
        Some(body + size)
    } else {
        return Err(TorrentError::Index("Matroska"));
    };

    Ok(Element { id, body, end })
}

async fn matroska(
    reader: &mut (impl AsyncRead + AsyncSeek + Unpin),
    len: u64,
) -> Result<(), TorrentError> {
    let header = element(reader, 0, len).await?;

    if header.id != EBML {
        return Err(TorrentError::Container);
    }

    let mut offset = header.end.ok_or(TorrentError::Index("Matroska"))?;
    let mut segment = None;

    for _ in 0..MAX_HEADERS {
        let item = element(reader, offset, len).await?;

        if item.id == SEGMENT {
            segment = Some(item);
            break;
        }

        offset = item.end.ok_or(TorrentError::Index("Matroska"))?;
    }

    let segment = segment.ok_or(TorrentError::Index("Matroska"))?;
    let limit = segment.end.unwrap_or(len);

    offset = segment.body;

    for _ in 0..MAX_HEADERS {
        let item = element(reader, offset, limit).await?;
        let end = item.end.ok_or(TorrentError::Index("Matroska"))?;

        if item.id == CUES {
            return read_index(reader, end - item.body, "Matroska").await;
        }

        if item.id == SEEK_HEAD
            && let Some(relative) = find_cues(reader, item.body, end).await?
            && relative < limit - segment.body
        {
            let cues = element(reader, segment.body + relative, limit).await?;

            if cues.id != CUES {
                return Err(TorrentError::Index("Matroska"));
            }

            return read_index(
                reader,
                cues.end.ok_or(TorrentError::Index("Matroska"))? - cues.body,
                "Matroska",
            )
            .await;
        }

        offset = end;
    }

    Err(TorrentError::Index("Matroska"))
}

async fn find_cues(
    reader: &mut (impl AsyncRead + AsyncSeek + Unpin),
    mut offset: u64,
    limit: u64,
) -> Result<Option<u64>, TorrentError> {
    for _ in 0..MAX_HEADERS {
        if offset == limit {
            return Ok(None);
        }

        let entry = element(reader, offset, limit).await?;
        let end = entry.end.ok_or(TorrentError::Index("Matroska"))?;

        if entry.id == SEEK {
            let (mut id, mut position) = (None, None);
            let mut field = entry.body;

            for _ in 0..MAX_HEADERS {
                if field == end {
                    break;
                }

                let item = element(reader, field, end).await?;

                field = item.end.ok_or(TorrentError::Index("Matroska"))?;

                if matches!(item.id, SEEK_ID | SEEK_POSITION)
                    && (1..=8).contains(&(field - item.body))
                {
                    let mut value = 0;

                    for _ in item.body..field {
                        value = (value << 8) | u64::from(reader.read_u8().await?);
                    }

                    match item.id {
                        SEEK_ID => id = Some(value),
                        SEEK_POSITION => position = Some(value),
                        _ => unreachable!(),
                    }
                }
            }

            if id == Some(CUES) {
                return Ok(position);
            }
        }

        offset = end;
    }

    Err(TorrentError::Index("Matroska"))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::{TorrentError, index::await_index};

    #[tokio::test]
    async fn mp4_requires_an_index_and_skips_media_payload() {
        let header = [0, 0, 0, 8, b'f', b't', b'y', b'p'];
        let media = [0, 0, 0, 8, b'm', b'd', b'a', b't'];

        let mut bytes = [header, media].concat();

        assert!(matches!(
            await_index(&mut Cursor::new(&bytes), bytes.len() as u64).await,
            Err(TorrentError::Index("MP4"))
        ));

        bytes.extend([0, 0, 0, 9, b'm', b'o', b'o', b'v', 1]);

        await_index(&mut Cursor::new(&bytes), bytes.len() as u64)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn matroska_follows_seekhead_to_cues() {
        let mut bytes = vec![
            0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0xff, 0x11, 0x4d, 0x9b, 0x74,
            0x8e, 0x4d, 0xbb, 0x8b, 0x53, 0xab, 0x84, 0x1c, 0x53, 0xbb, 0x6b, 0x53, 0xac, 0x81, 24,
            0x1f, 0x43, 0xb6, 0x75, 0xff, 0x1c, 0x53, 0xbb, 0x6b, 0x81, 1,
        ];

        await_index(&mut Cursor::new(&bytes), bytes.len() as u64)
            .await
            .unwrap();

        bytes[28] = 23;

        assert!(matches!(
            await_index(&mut Cursor::new(&bytes), bytes.len() as u64).await,
            Err(TorrentError::Index("Matroska"))
        ));
    }
}
