//! Pobieranie modelu mowy przy pierwszym uruchomieniu: ze wznawianiem i sumą kontrolną.
use crate::engine::{model_dir, models_dir};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8.tar.bz2";
const SHA256: &str = "daf0c8a415d98707b4d0815387d9fce02449725710f7447062578a5dd823d50b";
pub const SIZE: u64 = 487_805_035;
const NAME: &str = "parakeet-tdt-0.6b-ultra-int8";
/// Po rozpakowaniu, z zapasem.
const UNPACKED: u64 = 700_000_000;
/// Silero VAD (MIT) jest mały, więc jedzie razem z programem.
const VAD: &[u8] = include_bytes!("../assets/silero_vad.onnx");

/// Czy można rozpoznawać. Przy okazji uzupełnia mały model VAD.
pub fn ready() -> bool {
    let Ok(dir) = models_dir() else { return false };
    let vad = dir.join("silero_vad.onnx");
    let has_vad = vad.is_file() || std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&vad, VAD)).is_ok();
    has_vad && model_dir().is_ok()
}

/// Blokuje wątek. `progress` dostaje pobrane bajty i całość.
pub fn download(progress: impl FnMut(u64, u64)) -> Result<()> {
    let dir = models_dir()?;
    std::fs::create_dir_all(&dir)?;
    let part = dir.join(format!("{NAME}.part"));
    let have = std::fs::metadata(&part).map_or(0, |m| m.len());
    let free = crate::system::free_space(&dir)?;
    let need = SIZE.saturating_sub(have) + UNPACKED;
    if free < need {
        bail!("Za mało miejsca na dysku: potrzeba {} MB, wolne jest {} MB", need / 1_000_000, free / 1_000_000);
    }
    fetch(URL, SHA256, SIZE, &part, progress)?;
    unpack(&part, &dir.join(NAME))?;
    std::fs::remove_file(&part)?;
    Ok(())
}

pub(crate) fn fetch(url: &str, sha256: &str, size: u64, part: &Path, mut progress: impl FnMut(u64, u64)) -> Result<()> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(30)).build();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(part)?;
    let mut have = file.metadata()?.len();
    if have > size {
        file = std::fs::File::create(part)?;
        have = 0;
    }
    if have < size {
        let request = agent.get(url).set("Range", &format!("bytes={have}-"));
        let reply = request.call().map_err(|e| match e {
            ureq::Error::Status(code, _) => anyhow::anyhow!("Serwer z modelem odpowiedział błędem {code}"),
            ureq::Error::Transport(_) => anyhow::anyhow!("Brak połączenia z internetem"),
        })?;
        if reply.status() != 206 {
            file = std::fs::File::create(part)?; // serwer nie umie wznawiać, zaczynamy od nowa
            have = 0;
        }
        let mut body = reply.into_reader();
        let mut buf = vec![0; 256 * 1024];
        let mut shown = Instant::now();
        progress(have, size);
        loop {
            let n = body.read(&mut buf).context("Połączenie przerwane. Pobieranie można wznowić")?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).context("Nie mogę zapisać modelu na dysku")?;
            have += n as u64;
            if shown.elapsed() > Duration::from_millis(150) {
                shown = Instant::now();
                progress(have, size);
            }
        }
        anyhow::ensure!(have >= size, "Połączenie przerwane. Pobieranie można wznowić");
    }
    drop(file);
    progress(size, size);
    let mut hash = Sha256::new();
    let mut reader = std::fs::File::open(part)?;
    let mut buf = vec![0; 1024 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    drop(reader);
    if got != sha256 {
        std::fs::remove_file(part)?;
        bail!("Pobrany plik jest uszkodzony. Spróbuj jeszcze raz");
    }
    Ok(())
}

/// Rozpakowuje obok i dopiero gotowy katalog przenosi na miejsce.
fn unpack(archive: &Path, target: &Path) -> Result<()> {
    let tmp = target.with_extension("unpack");
    let _ = std::fs::remove_dir_all(&tmp);
    let file = std::io::BufReader::new(std::fs::File::open(archive)?);
    tar::Archive::new(bzip2::read::BzDecoder::new(file)).unpack(&tmp).context("Nie mogę rozpakować modelu")?;
    let inner = std::fs::read_dir(&tmp)?.flatten().map(|e| e.path()).find(|p| p.is_dir()).context("Pusty model")?;
    crate::system::rename(&inner, target)?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    /// Mały serwer: za pierwszym razem urywa w połowie, potem honoruje Range.
    fn serve(data: Vec<u8>) -> String {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/m", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for (i, s) in server.incoming().enumerate() {
                let mut s = s.unwrap();
                let mut from = 0;
                for l in BufReader::new(s.try_clone().unwrap()).lines().map_while(Result::ok) {
                    if let Some(r) = l.to_lowercase().strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap();
                    }
                    if l.is_empty() {
                        break;
                    }
                }
                let rest = &data[from..];
                write!(s, "HTTP/1.1 206 Partial\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len()).unwrap();
                s.write_all(if i == 0 { &rest[..rest.len() / 2] } else { rest }).unwrap();
            }
        });
        url
    }

    #[test]
    fn resumes_checks_and_unpacks() {
        let dir = std::env::temp_dir().join(format!("gwarek-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tar = tar::Builder::new(bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast()));
        let mut head = tar::Header::new_gnu();
        head.set_size(5);
        head.set_mode(0o644);
        tar.append_data(&mut head, "model-x/tokens.txt", &b"abcde"[..]).unwrap();
        let data = tar.into_inner().unwrap().finish().unwrap();
        let (size, sha) = (data.len() as u64, Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect::<String>());
        let url = serve(data);
        let part = dir.join("m.part");
        assert!(fetch(&url, &sha, size, &part, |_, _| ()).is_err());
        let left = std::fs::metadata(&part).unwrap().len();
        assert!(left > 0 && left < size);
        let mut first = None;
        fetch(&url, &sha, size, &part, |have, _| { first.get_or_insert(have); }).unwrap();
        assert_eq!(first, Some(left));
        unpack(&part, &dir.join("gotowy")).unwrap();
        assert_eq!(std::fs::read(dir.join("gotowy/tokens.txt")).unwrap(), b"abcde");
        assert!(fetch(&url, "zła suma", size, &part, |_, _| ()).is_err());
        assert!(!part.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
