//! Puts the icon, the version and the manifest into the program.

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
      <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
    </windowsSettings>
  </application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let mut resource = winresource::WindowsResource::new();
    // The other two stand beside the clock, on a light and on a dark taskbar.
    for (file, number) in [("icon/tsuta-trellis.ico", "1"), ("icon/tray-light.ico", "2"), ("icon/tray-dark.ico", "3")] {
        println!("cargo:rerun-if-changed={file}");
        resource.set_icon_with_id(file, number);
    }
    resource.set_manifest(MANIFEST);
    resource.set("ProductName", "Tsuta Trellis");
    resource.set("FileDescription", "Tsuta Trellis");
    resource.set_language(0x0409);
    resource.set("LegalCopyright", "Copyright (c) 2026 Phytoritas. MIT License.");
    resource.set("OriginalFilename", "tsuta-trellis.exe");
    resource.compile().expect("the Windows SDK compiles the resources");
}
