fn main() {
    println!("cargo:rerun-if-changed=assets/nihonium.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/nihonium.ico");
    r.set("ProductName", "Nihonium").set("FileDescription", "Nihonium").set("CompanyName", "hxypa").set("LegalCopyright", "\u{a9} 2026 hxypa");
    r.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
  </windowsSettings></application>
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>"#,
    );
    r.compile().expect("resource compile");
}
