use laravel::testing::prelude::*;
use std::fs;

fn png_size(path: &str) -> (u32, u32) {
    let bytes = fs::read(format!("public/icons/{path}")).unwrap_or_else(|_| panic!("{path} is missing"));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{path} is not a PNG");
    let at = |offset: usize| u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());

    (at(16), at(20))
}

#[laravel::test]
async fn the_manifest_makes_the_app_installable(app: Application) -> laravel::Result<()> {
    let manifest = app.get("/manifest.webmanifest").await;

    manifest
        .assert_ok()
        .assert_header_contains("content-type", "application/manifest+json");
    let manifest = manifest.json();
    assert_eq!(manifest["name"], "Regents");
    assert_eq!(manifest["short_name"], "Regents");
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(manifest["start_url"], "/");
    assert_eq!(manifest["scope"], "/");
    assert_eq!(manifest["id"], "/");
    assert_eq!(manifest["theme_color"], "#0a0d12");
    assert_eq!(manifest["background_color"], "#0a0d12");

    let icons = manifest["icons"].as_array().unwrap();
    let icon = |src: &str| {
        icons
            .iter()
            .find(|icon| icon["src"] == src)
            .unwrap_or_else(|| panic!("{src} not listed"))
    };
    assert_eq!(icon("/icons/icon-192.png")["sizes"], "192x192");
    assert_eq!(icon("/icons/icon-512.png")["sizes"], "512x512");
    let maskable = icon("/icons/icon-maskable-512.png");
    assert_eq!(maskable["sizes"], "512x512");
    assert_eq!(maskable["purpose"], "maskable");
    assert!(icons.iter().all(|icon| icon["type"] == "image/png"));

    Ok(())
}

#[laravel::test]
async fn the_service_worker_is_javascript_and_never_stale(app: Application) -> laravel::Result<()> {
    let worker = app.get("/sw.js").await;

    worker.assert_ok().assert_header_contains("content-type", "javascript");
    worker.assert_header_contains("cache-control", "no-cache");
    worker.assert_see("showNotification");

    Ok(())
}

#[test]
fn the_icons_are_real_files_with_the_sizes_the_install_needs() {
    assert_eq!(png_size("icon-192.png"), (192, 192));
    assert_eq!(png_size("icon-512.png"), (512, 512));
    assert_eq!(png_size("icon-maskable-512.png"), (512, 512));
    assert_eq!(png_size("apple-touch-icon.png"), (180, 180));
    assert_eq!(png_size("badge-96.png"), (96, 96));
    assert!(
        fs::metadata("public/icons/icon.svg").is_ok(),
        "the SVG source is committed"
    );
}

#[laravel::test]
async fn the_root_page_links_the_manifest_the_icon_and_the_theme_colors(app: Application) -> laravel::Result<()> {
    let page = app.get("/login").await;

    page.assert_ok()
        .assert_see(r#"<link rel="icon" href="/favicon.ico" sizes="48x48">"#)
        .assert_see(r#"<link rel="icon" href="/favicon.svg" type="image/svg+xml">"#)
        .assert_see(r#"<link rel="manifest" href="/manifest.webmanifest">"#)
        .assert_see(r#"<link rel="apple-touch-icon" href="/icons/apple-touch-icon.png">"#)
        .assert_see(r##"<meta name="theme-color" content="#f4f7fa" media="(prefers-color-scheme: light)">"##)
        .assert_see(r##"<meta name="theme-color" content="#0a0d12" media="(prefers-color-scheme: dark)">"##)
        .assert_see(r#"<meta name="mobile-web-app-capable" content="yes">"#)
        .assert_see(r#"<meta name="apple-mobile-web-app-capable" content="yes">"#)
        .assert_see(r#"<meta name="apple-mobile-web-app-title" content="Regents">"#)
        .assert_see(r#"<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">"#);

    Ok(())
}

#[test]
fn the_favicon_is_the_robot_of_the_app_icon() {
    let svg = fs::read_to_string("public/favicon.svg").expect("favicon.svg is missing");
    let robot = fs::read_to_string("public/icons/icon.svg").unwrap();
    for part in [r##"fill="#e7edf4""##, r##"stroke="#22d3ee""##, r##"fill="#070b11""##] {
        assert!(
            svg.contains(part) && robot.contains(part),
            "{part} differs from icon.svg"
        );
    }

    let ico = fs::read("public/favicon.ico").unwrap();
    assert_eq!(&ico[..4], b"\0\0\x01\0", "favicon.ico is not an ICO");
    let sizes: Vec<u8> = (0..usize::from(ico[4])).map(|entry| ico[6 + entry * 16]).collect();
    assert_eq!(sizes, [16, 32, 48]);
}
