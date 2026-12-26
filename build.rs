use std::path::PathBuf;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="ModPlayer" version="2.7.0.0" processorArchitecture="amd64"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let vendor = root.join("vendor").join("libopenmpt");

    // Import-Library von libopenmpt
    println!("cargo:rustc-link-search=native={}", vendor.join("lib").display());
    println!("cargo:rerun-if-changed=vendor/libopenmpt");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // DLLs neben die erzeugte EXE kopieren, damit `cargo run` funktioniert
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    if let Some(profile_dir) = out.ancestors().nth(3) {
        if let Ok(entries) = std::fs::read_dir(vendor.join("bin")) {
            for e in entries.flatten() {
                let _ = std::fs::copy(e.path(), profile_dir.join(e.file_name()));
            }
        }
    }

    // Icon und Versionsinfos in die EXE einbetten
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "MOD Player");
        res.set("FileDescription", "MOD Player");
        res.set("LegalCopyright", "Copyright 2026 the-soundlab (Apache-2.0); Wiedergabe: libopenmpt (BSD-3-Clause)");
        // Moderne Steuerelemente (Common Controls 6) und scharfe Darstellung bei hoher DPI
        res.set_manifest(MANIFEST);
        if let Err(e) = res.compile() {
            println!("cargo:warning=Icon konnte nicht eingebettet werden: {e}");
        }
    }
}
