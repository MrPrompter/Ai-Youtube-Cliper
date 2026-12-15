use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::core::library::validate_session_id;
use crate::logger::AppLogger;

pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

pub fn percent_decode_query(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Lightweight local HTTP/1.1 byte-range server (`127.0.0.1:<ephemeral_port>`)
/// so WebView2's singleton `<audio>` element streams large local MP3/audio files
/// cleanly with `Range: bytes=...` without JS Blob allocation, plus cached thumbnails.
pub struct MediaServer {
    port: u16,
    active_file: Arc<Mutex<Option<PathBuf>>>,
    library_dir: Arc<Mutex<Option<PathBuf>>>,
    version: AtomicU64,
}

impl MediaServer {
    pub fn start() -> Self {
        let active_file: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
        let library_dir: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                AppLogger::error(format!("Failed to bind local media server: {}", e), None);
                return Self {
                    port: 0,
                    active_file,
                    library_dir,
                    version: AtomicU64::new(1),
                };
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);

        let files_ref = Arc::clone(&active_file);
        let lib_ref = Arc::clone(&library_dir);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let f = Arc::clone(&files_ref);
                let l = Arc::clone(&lib_ref);
                thread::spawn(move || {
                    let _ = handle_connection(stream, &f, &l);
                });
            }
        });

        Self {
            port,
            active_file,
            library_dir,
            version: AtomicU64::new(1),
        }
    }

    pub fn set_library_dir(&self, path: PathBuf) {
        if let Ok(mut guard) = self.library_dir.lock() {
            *guard = Some(path);
        }
    }

    pub fn set_active_file(&self, path: Option<PathBuf>) {
        if let Ok(mut guard) = self.active_file.lock() {
            *guard = path;
        }
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    pub fn stream_url(&self) -> Option<String> {
        let has_file = self
            .active_file
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|p| p.exists());
        if has_file && self.port > 0 {
            let v = self.version.load(Ordering::SeqCst);
            Some(format!("http://127.0.0.1:{}/media?v={}", self.port, v))
        } else {
            None
        }
    }

    pub fn thumbnail_url(&self, session_id: &str) -> Option<String> {
        let clean_id = validate_session_id(session_id).ok()?;
        let lib = self.library_dir.lock().ok().and_then(|g| g.clone())?;
        let thumb = lib.join(clean_id).join("thumbnail.jpg");
        if thumb.exists() && thumb.is_file() && self.port > 0 {
            Some(format!(
                "http://127.0.0.1:{}/thumb?id={}",
                self.port,
                percent_encode_query(clean_id)
            ))
        } else {
            None
        }
    }
}

fn content_type_for_path(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" => "audio/ogg",
        "opus" => "audio/opus",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "webm" => "audio/webm",
        _ => "application/octet-stream",
    }
}

fn parse_range_header(header_val: &str, total_len: u64) -> Option<(u64, u64)> {
    let val = header_val.trim();
    let spec = val.strip_prefix("bytes=")?;
    let first_range = spec.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;

    if start_str.is_empty() {
        let suffix: u64 = end_str.trim().parse().ok()?;
        if suffix == 0 || total_len == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }

    let start: u64 = start_str.trim().parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_str.trim().is_empty() {
        total_len - 1
    } else {
        end_str.trim().parse::<u64>().ok()?.min(total_len - 1)
    };

    if end < start {
        None
    } else {
        Some((start, end))
    }
}

fn handle_connection(
    mut stream: TcpStream,
    active_file: &Arc<Mutex<Option<PathBuf>>>,
    library_dir: &Arc<Mutex<Option<PathBuf>>>,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let req_target = parts.next().unwrap_or("/");

    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("Range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Range\r\nAccess-Control-Allow-Methods: GET, HEAD, OPTIONS\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    }

    if req_target.starts_with("/thumb") {
        let query = req_target.split_once('?').map(|(_, q)| q).unwrap_or("");
        let id_raw = query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == "id")
            .map(|(_, v)| percent_decode_query(v))
            .unwrap_or_default();

        let thumb_path = validate_session_id(&id_raw)
            .ok()
            .and_then(|clean_id| {
                library_dir
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .map(|lib| lib.join(clean_id).join("thumbnail.jpg"))
            })
            .filter(|p| p.exists() && p.is_file());

        let Some(tp) = thumb_path else {
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
            stream.write_all(resp.as_bytes())?;
            return Ok(());
        };

        let mut tf = File::open(&tp)?;
        let len = tf.metadata()?.len();
        let header = format!(
            "HTTP/1.1 200 OK\r\n\
             Content-Type: image/jpeg\r\n\
             Content-Length: {}\r\n\
             Cache-Control: public, max-age=3600\r\n\
             Access-Control-Allow-Origin: *\r\n\
             Connection: close\r\n\r\n",
            len
        );
        stream.write_all(header.as_bytes())?;
        if method != "HEAD" {
            stream_file_range(&mut tf, &mut stream, 0, len)?;
        }
        return Ok(());
    }

    let file_path = active_file.lock().ok().and_then(|g| g.clone());
    let Some(path) = file_path.filter(|p| p.exists() && p.is_file()) else {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";
        stream.write_all(resp.as_bytes())?;
        return Ok(());
    };

    let mut file = File::open(&path)?;
    let total_len = file.metadata()?.len();
    let mime = content_type_for_path(&path);

    if let Some(range_val) = range_header {
        if let Some((start, end)) = parse_range_header(&range_val, total_len) {
            let chunk_len = end - start + 1;
            let header = format!(
                "HTTP/1.1 206 Partial Content\r\n\
                 Content-Type: {}\r\n\
                 Content-Length: {}\r\n\
                 Content-Range: bytes {}-{}/{}\r\n\
                 Accept-Ranges: bytes\r\n\
                 Cache-Control: no-store\r\n\
                 Access-Control-Allow-Origin: *\r\n\
                 Connection: close\r\n\r\n",
                mime, chunk_len, start, end, total_len
            );
            stream.write_all(header.as_bytes())?;
            if method != "HEAD" {
                stream_file_range(&mut file, &mut stream, start, chunk_len)?;
            }
            return Ok(());
        } else {
            let resp = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                total_len
            );
            stream.write_all(resp.as_bytes())?;
            return Ok(());
        }
    }

    let header = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Accept-Ranges: bytes\r\n\
         Cache-Control: no-store\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        mime, total_len
    );
    stream.write_all(header.as_bytes())?;
    if method != "HEAD" {
        stream_file_range(&mut file, &mut stream, 0, total_len)?;
    }

    Ok(())
}

fn stream_file_range(
    file: &mut File,
    stream: &mut TcpStream,
    start: u64,
    mut remaining: u64,
) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(start))?;
    let mut buf = [0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read])?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_range_header_valid_and_bounds() {
        assert_eq!(parse_range_header("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range_header("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range_header("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range_header("bytes=1200-1500", 1000), None);
    }

    #[test]
    fn test_content_type_for_native_and_cached_audio() {
        assert_eq!(content_type_for_path(Path::new("audio.m4a")), "audio/mp4");
        assert_eq!(content_type_for_path(Path::new("audio.webm")), "audio/webm");
        assert_eq!(content_type_for_path(Path::new("audio.mp3")), "audio/mpeg");
    }

    #[test]
    fn test_http_byte_range_streaming() {
        let tmp = std::env::temp_dir().join("yttcliper_range_test.mp3");
        std::fs::write(&tmp, b"0123456789ABCDEF").unwrap();

        let server = MediaServer::start();
        server.set_active_file(Some(tmp.clone()));
        let url = server.stream_url().unwrap();
        let addr = url.strip_prefix("http://").unwrap().split('/').next().unwrap();

        let mut conn = TcpStream::connect(addr).unwrap();
        conn.write_all(b"GET /media HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=4-9\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        conn.read_to_string(&mut resp).unwrap();

        assert!(resp.contains("206 Partial Content"));
        assert!(resp.contains("Content-Range: bytes 4-9/16"));
        assert!(resp.ends_with("456789"));

        let _ = std::fs::remove_file(tmp);
    }
}
