use std::io::{self, Read, Seek, SeekFrom};

use ureq::http::StatusCode;

use crate::{Client, Error, Failure, Method, classify};

const PART: u64 = 64 * 1024;

#[derive(Debug)]
pub struct RemoteFile<'client> {
    at: u64,
    client: &'client Client,
    held: Vec<u8>,
    limit: u64,
    size: u64,
    start: u64,
    url: String,
}

struct Part {
    bytes: Vec<u8>,
    size: u64,
    start: u64,
}

impl Client {
    #[inline]
    pub fn remote_file(&self, url: &str, limit: u64) -> Result<RemoteFile<'_>, Error> {
        let part = match self.part(url, Some(&format!("bytes=-{PART}")), limit) {
            Err(Error::Status { code, .. }) if code == StatusCode::RANGE_NOT_SATISFIABLE => {
                self.part(url, None, limit)?
            }
            part => part?,
        };
        Ok(RemoteFile {
            at: 0,
            client: self,
            held: part.bytes,
            limit,
            size: part.size,
            start: part.start,
            url: url.to_owned(),
        })
    }

    fn part(&self, url: &str, range: Option<&str>, limit: u64) -> Result<Part, Error> {
        self.each_url(url, |url| {
            self.retrying(|| {
                let headers: Vec<_> = range.map(|range| ("Range", range)).into_iter().collect();
                let response = self.call(Method::Get, url, &headers)?;
                let ranged = (response.status() == StatusCode::PARTIAL_CONTENT).then(|| {
                    response
                        .headers()
                        .get("content-range")
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default()
                        .to_owned()
                });
                let bytes = response
                    .into_body()
                    .into_with_config()
                    .limit(limit)
                    .read_to_vec()
                    .map_err(|error| classify(url, &error))?;
                let length = length(&bytes);
                let Some(header) = ranged else {
                    return Ok(Part {
                        bytes,
                        size: length,
                        start: 0,
                    });
                };
                let (start, size) = parse_range(&header, length)
                    .ok_or_else(|| Failure::Final(bad_range(url, &header)))?;
                Ok(Part { bytes, size, start })
            })
        })
    }
}

impl RemoteFile<'_> {
    fn hold_from(&mut self, from: u64) -> Result<(), Error> {
        let Some(last) = self.start.checked_sub(1) else {
            return Ok(());
        };
        let too_large = || Error::TooLarge {
            url: self.url.clone(),
            limit: self.limit,
        };
        let room = self
            .limit
            .checked_sub(length(&self.held))
            .ok_or_else(too_large)?;
        if self.start.saturating_sub(from) > room {
            return Err(too_large());
        }
        let range = format!("bytes={from}-{last}");
        let part = self.client.part(&self.url, Some(&range), self.limit)?;
        if part.start == 0 && length(&part.bytes) == self.size {
            self.held = part.bytes;
        } else if part.start == from
            && part.size == self.size
            && from.saturating_add(length(&part.bytes)) == self.start
        {
            drop(self.held.splice(..0, part.bytes));
        } else {
            return Err(bad_range(&self.url, &range));
        }
        self.start = part.start;
        Ok(())
    }
}

impl Read for RemoteFile<'_> {
    #[inline]
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at < self.start {
            let from = self.at.min(self.start.saturating_sub(PART));
            self.hold_from(from).map_err(io::Error::other)?;
        }
        let offset =
            usize::try_from(self.at.saturating_sub(self.start)).map_err(io::Error::other)?;
        let read = self.held.get(offset..).unwrap_or_default().read(buf)?;
        self.at = self.at.saturating_add(u64::try_from(read).unwrap_or(0));
        Ok(read)
    }
}

impl Seek for RemoteFile<'_> {
    #[inline]
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

fn bad_range(url: &str, range: &str) -> Error {
    Error::Transport {
        url: url.to_owned(),
        message: format!("the server sent a Content-Range that does not fit: {range:?}"),
    }
}

fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn parse_range(header: &str, length: u64) -> Option<(u64, u64)> {
    let (range, size) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (start, last) = range.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let last: u64 = last.parse().ok()?;
    let size: u64 = size.parse().ok()?;
    let fits = last.checked_sub(start)?.checked_add(1)? == length && last < size;
    fits.then_some((start, size))
}
