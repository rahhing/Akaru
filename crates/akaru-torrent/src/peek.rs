use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Weak},
};

use akaru_player::{ProtocolStream, StreamProtocol};
use librqbit::{Api, api::TorrentIdOrHash};

use crate::{ReadyFile, ReadyFiles, SCHEME, parse_uri};

struct Peek {
    disk: File,
    ready: Arc<ReadyFile>,
    api: Api,
    position: u64,
}

impl Peek {
    fn downloaded_until(&self, end: u64) -> io::Result<u64> {
        let geometry = self.ready.geometry;
        let (pieces, _) = self
            .api
            .api_dump_haves(TorrentIdOrHash::Hash(self.ready.torrent.info_hash()))
            .map_err(|_| io::Error::from(io::ErrorKind::NotConnected))?;

        let mut available = self.position;

        for piece in geometry.pieces(self.position, end) {
            if !pieces.get(piece as usize).is_some_and(|bit| *bit) {
                break;
            }
            available = ((piece + 1) * geometry.piece_len)
                .saturating_sub(geometry.offset)
                .min(end);
        }

        Ok(available)
    }
}

impl Read for Peek {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let length = self.ready.geometry.len;

        if buf.is_empty() || self.position >= length {
            return Ok(0);
        }

        let end = self.position.saturating_add(buf.len() as u64).min(length);
        let available = self.downloaded_until(end)?;

        if available <= self.position {
            return Err(io::ErrorKind::WouldBlock.into());
        }

        let wanted = (available - self.position) as usize;

        self.disk.seek(SeekFrom::Start(self.position))?;

        let read = self.disk.read(&mut buf[..wanted])?;

        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for Peek {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        let length = self.ready.geometry.len;
        let target = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => length.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;

        self.position = target;
        Ok(target)
    }
}

pub(crate) fn protocol(files: ReadyFiles, api: Api) -> StreamProtocol {
    StreamProtocol {
        scheme: SCHEME.to_owned(),
        open: Arc::new(move |uri| {
            let (hash, file) = parse_uri(uri).ok_or(io::ErrorKind::InvalidInput)?;

            let ready = files
                .lock()
                .get(&(hash, file))
                .and_then(Weak::upgrade)
                .ok_or(io::ErrorKind::NotFound)?;
            let path = ready
                .torrent
                .with_metadata(|metadata| {
                    metadata
                        .file_infos
                        .get(file)
                        .map(|info| ready.torrent.output_folder().join(&info.relative_filename))
                })
                .ok()
                .flatten()
                .ok_or(io::ErrorKind::NotFound)?;
            let size = ready.geometry.len as i64;
            let disk = File::open(path)?;

            Ok(ProtocolStream::new(
                Peek {
                    disk,
                    ready,
                    api: api.clone(),
                    position: 0,
                },
                size,
            ))
        }),
    }
}
