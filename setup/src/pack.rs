//! Baut ModPlayer-Setup-x.y.z.exe: hängt die Programmdateien an das Setup-Programm an
//! (Aufbau siehe payload.rs).
//!
//! modplayer-pack --stub <ModPlayer-Setup.exe> --root <Projektordner> --exe <ModPlayer.exe>
//!                 --version <x.y.z> --out <Setup-Datei>

#[allow(dead_code)] // (den Rest verwendet das Setup)
mod payload;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use payload::{Entry, Footer, Index};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Dateien neben ModPlayer.exe: (Name im Programmordner, Quelle relativ zum Projektordner).
const EXTRA_FILES: [(&str, &str); 12] = [
    ("libopenmpt.dll", "vendor/libopenmpt/bin/libopenmpt.dll"),
    ("openmpt-mpg123.dll", "vendor/libopenmpt/bin/openmpt-mpg123.dll"),
    ("openmpt-ogg.dll", "vendor/libopenmpt/bin/openmpt-ogg.dll"),
    ("openmpt-vorbis.dll", "vendor/libopenmpt/bin/openmpt-vorbis.dll"),
    ("openmpt-zlib.dll", "vendor/libopenmpt/bin/openmpt-zlib.dll"),
    ("msvcp140.dll", "vendor/vcruntime/msvcp140.dll"),
    ("vcruntime140.dll", "vendor/vcruntime/vcruntime140.dll"),
    ("vcruntime140_1.dll", "vendor/vcruntime/vcruntime140_1.dll"),
    ("LICENSE", "LICENSE"),
    ("NOTICE", "NOTICE"),
    ("THIRD-PARTY-LICENSES.txt", "installer/THIRD-PARTY-LICENSES.txt"),
    ("README.md", "README.md"),
];

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (Some(stub), Some(root), Some(exe), Some(version), Some(out)) =
        (arg(&args, "--stub"), arg(&args, "--root"), arg(&args, "--exe"), arg(&args, "--version"), arg(&args, "--out"))
    else {
        eprintln!("usage: modplayer-pack --stub <setup stub> --root <project folder> --exe <ModPlayer.exe> --version <x.y.z> --out <setup exe>");
        std::process::exit(2);
    };
    if let Err(e) = pack(Path::new(&stub), Path::new(&root), Path::new(&exe), &version, Path::new(&out)) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn pack(stub: &Path, root: &Path, exe: &Path, version: &str, out: &Path) -> io::Result<()> {
    let mut files: Vec<(String, PathBuf)> = vec![("ModPlayer.exe".into(), exe.to_path_buf())];
    for (name, source) in EXTRA_FILES {
        files.push((name.into(), root.join(source)));
    }

    // der Stub ohne früheren Inhalt (falls ein fertiges Setup noch einmal gepackt wird) und
    // ohne Signatur (das fertige Setup wird als Ganzes signiert)
    let mut stub_file = File::open(stub)?;
    let stub_len = match Footer::read(&mut stub_file)? {
        Some(f) => f.data_offset,
        None => payload::unsigned_len(&mut stub_file)?,
    };
    stub_file.seek(SeekFrom::Start(0))?;
    let mut stub_bytes = Vec::new();
    (&mut stub_file).take(stub_len).read_to_end(&mut stub_bytes)?;
    payload::clear_signature_entry(&mut stub_bytes);

    let tmp = out.with_extension("exe.part");
    let mut writer = BufWriter::with_capacity(1 << 20, File::create(&tmp)?);
    writer.write_all(&stub_bytes)?;

    let mut crc = Crc::new();
    let mut entries = Vec::new();
    let mut encoder = DeflateEncoder::new(CountingWriter { inner: writer, count: 0 }, Compression::best());
    let mut buf = vec![0u8; 1 << 20];
    for (name, path) in &files {
        let mut f = File::open(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let mut size = 0u64;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            encoder.write_all(&buf[..n])?;
            size += n as u64;
        }
        println!("{name}: {size} bytes");
        entries.push(Entry { path: name.clone(), size });
    }
    let counting = encoder.finish()?;
    let data_len = counting.count;
    let mut writer = counting.inner;
    let index = Index { version: version.into(), files: entries };
    let mut json = serde_json::to_vec(&index)?;
    // auf einem Vielfachen von 8 enden (eine Authenticode-Signatur folgt dann direkt)
    while !(stub_len + data_len + json.len() as u64 + payload::FOOTER_LEN).is_multiple_of(8) {
        json.push(b' ');
    }
    writer.write_all(&json)?;
    let footer = Footer { data_offset: stub_len, data_len, index_len: json.len() as u64, crc: crc.sum() };
    writer.write_all(&footer.to_bytes())?;
    writer.flush()?;
    drop(writer);
    std::fs::rename(&tmp, out)?;
    let total: u64 = index.files.iter().map(|e| e.size).sum();
    println!(
        "{}: {} files, {:.1} MB -> {:.1} MB (setup program {:.1} MB)",
        out.display(),
        index.files.len(),
        total as f64 / 1e6,
        (stub_len + data_len) as f64 / 1e6,
        stub_len as f64 / 1e6
    );
    // einmal zurücklesen
    let payload = payload::open(out)?.ok_or_else(payload::damaged)?;
    payload.extract(|_, _| Ok(()))?;
    println!("check: OK");
    Ok(())
}

struct CountingWriter<W: Write> {
    inner: W,
    count: u64,
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(data)?;
        self.count += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
