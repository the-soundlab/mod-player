//! Das Programm in der Setup-Datei (Aufbau wie beim Setup des 3D Audio Mixers):
//!
//! ```text
//! [Setup-Programm („Stub“)][Deflate-Daten][Index-JSON][Fußzeile, 40 Byte]
//! Fußzeile = "MODPLSTP" | Datenbeginn u64 | Datenlänge u64 | Indexlänge u64 | CRC-32 u32 | 0 u32
//! ```
//!
//! Die Deflate-Daten sind die Dateien des Index hintereinander; die CRC-32 gilt für sie
//! unkomprimiert. Ohne Fußzeile ist die EXE nur der Stub (das ist Uninstall.exe).
//!
//! Signiertes Setup: signtool hängt die Authenticode-Zertifikatstabelle hinter die Fußzeile
//! und trägt sie im PE-Sicherheitsverzeichnis ein. Die Fußzeile wird dann vor der Tabelle
//! gefunden; der Packer lässt die Datei auf einem Vielfachen von 8 enden, damit signtool
//! nicht auffüllen muss (ein paar Nullbytes Auffüllung werden trotzdem vertragen).

use flate2::read::DeflateDecoder;
use flate2::CrcReader;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"MODPLSTP";
pub const FOOTER_LEN: u64 = 40;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// Relativer Pfad mit "/" („ModPlayer.exe“).
    pub path: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Index {
    pub version: String,
    pub files: Vec<Entry>,
}

#[derive(Clone, Copy, Debug)]
pub struct Footer {
    pub data_offset: u64,
    pub data_len: u64,
    pub index_len: u64,
    pub crc: u32,
}

impl Footer {
    #[allow(dead_code)] // (vom Packer verwendet)
    pub fn to_bytes(self) -> [u8; FOOTER_LEN as usize] {
        let mut out = [0u8; FOOTER_LEN as usize];
        out[..8].copy_from_slice(MAGIC);
        out[8..16].copy_from_slice(&self.data_offset.to_le_bytes());
        out[16..24].copy_from_slice(&self.data_len.to_le_bytes());
        out[24..32].copy_from_slice(&self.index_len.to_le_bytes());
        out[32..36].copy_from_slice(&self.crc.to_le_bytes());
        out
    }

    /// Die Fußzeile am Ende von `file` (vor einer Signatur), falls es eine gibt.
    pub fn read(file: &mut File) -> io::Result<Option<Footer>> {
        let signed_end = unsigned_len(file)?;
        // (signtool füllt mit Nullen auf 8 Byte auf, wenn der Inhalt nicht dort endet)
        for padding in 0..8u64 {
            let Some(len) = signed_end.checked_sub(padding) else { break };
            if len < FOOTER_LEN {
                break;
            }
            if padding > 0 {
                file.seek(SeekFrom::Start(len))?;
                let mut zero = [0u8; 1];
                file.read_exact(&mut zero)?;
                if zero[0] != 0 {
                    break;
                }
            }
            if let Some(footer) = Footer::read_at(file, len)? {
                return Ok(Some(footer));
            }
        }
        Ok(None)
    }

    /// Die Fußzeile, die bei `len` endet, falls es eine gibt.
    fn read_at(file: &mut File, len: u64) -> io::Result<Option<Footer>> {
        file.seek(SeekFrom::Start(len - FOOTER_LEN))?;
        let mut b = [0u8; FOOTER_LEN as usize];
        file.read_exact(&mut b)?;
        if &b[..8] != MAGIC {
            return Ok(None);
        }
        let u64_at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let footer = Footer {
            data_offset: u64_at(8),
            data_len: u64_at(16),
            index_len: u64_at(24),
            crc: u32::from_le_bytes(b[32..36].try_into().unwrap()),
        };
        let end = footer.data_offset.checked_add(footer.data_len).and_then(|v| v.checked_add(footer.index_len));
        if end != Some(len - FOOTER_LEN) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "footer does not match the file length"));
        }
        Ok(Some(footer))
    }
}

#[derive(Clone)]
pub struct Payload {
    pub exe: PathBuf,
    pub footer: Footer,
    pub index: Index,
}

/// Öffnet den Inhalt von `exe` (None: es ist nur der Stub).
pub fn open(exe: &Path) -> io::Result<Option<Payload>> {
    let mut file = File::open(exe)?;
    let Some(footer) = Footer::read(&mut file)? else { return Ok(None) };
    file.seek(SeekFrom::Start(footer.data_offset + footer.data_len))?;
    let mut json = vec![0u8; footer.index_len as usize];
    file.read_exact(&mut json)?;
    let index: Index = serde_json::from_slice(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some(Payload { exe: exe.to_path_buf(), footer, index }))
}

impl Payload {
    /// Größe aller Dateien in Byte.
    pub fn total(&self) -> u64 {
        self.index.files.iter().map(|e| e.size).sum()
    }

    /// Schreibt das Setup-Programm ohne Inhalt (die Deinstallation). Die Signatur eines
    /// signierten Setups bleibt zurück, deshalb wird ihr Eintrag geleert (er zeigte sonst
    /// hinter das Dateiende).
    pub fn copy_stub(&self, to: &Path) -> io::Result<()> {
        let mut from = File::open(&self.exe)?.take(self.footer.data_offset);
        let mut stub = Vec::new();
        from.read_to_end(&mut stub)?;
        clear_signature_entry(&mut stub);
        let mut out = File::create(to)?;
        io::Write::write_all(&mut out, &stub)?;
        out.sync_all()
    }

    /// Liest alle Daten einmal und prüft sie (bevor irgendetwas geschrieben wird).
    pub fn verify(&self) -> io::Result<()> {
        self.extract(|_, _| Ok(()))
    }

    /// Entpackt die Dateien in der Reihenfolge des Index: `sink` bekommt jeden Eintrag mit
    /// einem Leser für seinen Inhalt (was er nicht liest, wird übersprungen). Schlägt fehl,
    /// wenn die Daten beschädigt sind (CRC, Länge).
    pub fn extract(&self, mut sink: impl FnMut(&Entry, &mut dyn Read) -> io::Result<()>) -> io::Result<()> {
        let mut file = File::open(&self.exe)?;
        file.seek(SeekFrom::Start(self.footer.data_offset))?;
        let compressed = BufReader::with_capacity(1 << 20, file.take(self.footer.data_len));
        let mut data = CrcReader::new(Corrupt(DeflateDecoder::new(compressed)));
        for entry in &self.index.files {
            let mut part = (&mut data).take(entry.size);
            sink(entry, &mut part)?;
            io::copy(&mut part, &mut io::sink())?;
            if part.limit() != 0 {
                return Err(damaged());
            }
        }
        // danach darf nichts mehr kommen, und die Prüfsumme muss stimmen
        let mut rest = [0u8; 1];
        if data.read(&mut rest)? != 0 || data.crc().sum() != self.footer.crc {
            return Err(damaged());
        }
        Ok(())
    }
}

/// Meldet einen kaputten Deflate-Strom (flate2: InvalidInput) als beschädigte Daten.
struct Corrupt<R>(R);

impl<R: Read> Read for Corrupt<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf).map_err(|e| if e.kind() == io::ErrorKind::InvalidInput { damaged() } else { e })
    }
}

/// Stelle des PE-Sicherheitsverzeichnis-Eintrags (Dateiposition und Größe der
/// Zertifikatstabelle) in den Kopfdaten `head`; None, wenn es keine PE-Datei ist.
fn security_entry(head: &[u8]) -> Option<usize> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(head.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(head.get(i..i + 4)?.try_into().ok()?));
    if head.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(0x3c)? as usize;
    if head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let optional = pe + 24;
    let (count_at, dirs) = match u16_at(optional)? {
        0x10b => (optional + 92, optional + 96),
        0x20b => (optional + 108, optional + 112),
        _ => return None,
    };
    // IMAGE_DIRECTORY_ENTRY_SECURITY = 4
    let entry = dirs + 4 * 8;
    (u32_at(count_at)? > 4 && head.len() >= entry + 8).then_some(entry)
}

/// Länge von `file` ohne eine Authenticode-Signatur am Ende.
pub fn unsigned_len(file: &mut File) -> io::Result<u64> {
    let len = file.metadata()?.len();
    let mut head = vec![0u8; len.min(4096) as usize];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    let Some(entry) = security_entry(&head) else { return Ok(len) };
    let offset = u32::from_le_bytes(head[entry..entry + 4].try_into().unwrap()) as u64;
    let size = u32::from_le_bytes(head[entry + 4..entry + 8].try_into().unwrap()) as u64;
    Ok(if offset > 0 && size > 0 && offset + size == len { offset } else { len })
}

/// Leert den Sicherheitsverzeichnis-Eintrag der PE-Datei in `bytes`, wenn er dahinter
/// zeigt (die Signatur wurde abgeschnitten).
pub fn clear_signature_entry(bytes: &mut [u8]) {
    let Some(entry) = security_entry(&bytes[..bytes.len().min(4096)]) else { return };
    let offset = u32::from_le_bytes(bytes[entry..entry + 4].try_into().unwrap()) as usize;
    if offset != 0 && offset >= bytes.len() {
        bytes[entry..entry + 8].fill(0);
    }
}

pub fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "damaged setup data")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ein kleinster PE32+-Kopf (MZ, e_lfanew, PE, COFF, optionaler Kopf mit 16
    /// Datenverzeichnissen), aufgefüllt auf `len`.
    fn fake_pe(len: usize) -> Vec<u8> {
        let mut b = vec![0u8; len];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let optional = 0x80 + 24;
        b[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        b[optional + 108..optional + 112].copy_from_slice(&16u32.to_le_bytes());
        b
    }

    fn security(bytes: &[u8]) -> (u32, u32) {
        let entry = security_entry(bytes).unwrap();
        (
            u32::from_le_bytes(bytes[entry..entry + 4].try_into().unwrap()),
            u32::from_le_bytes(bytes[entry + 4..entry + 8].try_into().unwrap()),
        )
    }

    #[test]
    fn footer_is_found_in_front_of_a_signature() {
        let dir = std::env::temp_dir().join(format!("ms-payload-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let stub_len = 1024usize;
        let mut file = fake_pe(stub_len);
        let data = vec![7u8; 100];
        let json = br#"{"version":"1.0.0","files":[]}"#;
        file.extend_from_slice(&data);
        file.extend_from_slice(json);
        let footer = Footer { data_offset: stub_len as u64, data_len: 100, index_len: json.len() as u64, crc: 42 };
        file.extend_from_slice(&footer.to_bytes());
        let unsigned = dir.join("unsigned.exe");
        std::fs::write(&unsigned, &file).unwrap();
        let read = |p: &Path| Footer::read(&mut File::open(p).unwrap()).unwrap();
        assert_eq!(read(&unsigned).map(|f| f.index_len), Some(json.len() as u64));

        // signiert: Nullen bis 8 Byte, dann eine Zertifikatstabelle
        let mut signed = file.clone();
        while !signed.len().is_multiple_of(8) {
            // (auffüllen wie signtool)
            signed.push(0);
        }
        let cert_offset = signed.len() as u32;
        signed.extend_from_slice(&[0xAB; 64]);
        let entry = security_entry(&signed).unwrap();
        signed[entry..entry + 4].copy_from_slice(&cert_offset.to_le_bytes());
        signed[entry + 4..entry + 8].copy_from_slice(&64u32.to_le_bytes());
        let signed_path = dir.join("signed.exe");
        std::fs::write(&signed_path, &signed).unwrap();
        assert_eq!(unsigned_len(&mut File::open(&signed_path).unwrap()).unwrap(), cert_offset as u64);
        let found = read(&signed_path).expect("Fußzeile vor der Signatur");
        assert_eq!((found.data_offset, found.data_len, found.crc), (stub_len as u64, 100, 42));

        // die daraus kopierte Deinstallation hat keinen ins Leere zeigenden Signatureintrag
        let payload = Payload {
            exe: signed_path.clone(),
            footer: found,
            index: Index { version: "1.0.0".into(), files: Vec::new() },
        };
        let stub = dir.join("Uninstall.exe");
        payload.copy_stub(&stub).unwrap();
        let copied = std::fs::read(&stub).unwrap();
        assert_eq!(copied.len(), stub_len);
        assert_eq!(security(&copied), (0, 0));
        assert!(read(&stub).is_none());

        // ein kaputter Signatureintrag wird übergangen (Fußzeile ganz am Ende)
        let mut odd = file.clone();
        let entry = security_entry(&odd).unwrap();
        odd[entry..entry + 4].copy_from_slice(&5000u32.to_le_bytes());
        odd[entry + 4..entry + 8].copy_from_slice(&64u32.to_le_bytes());
        let odd_path = dir.join("odd.exe");
        std::fs::write(&odd_path, &odd).unwrap();
        assert!(read(&odd_path).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }
}
