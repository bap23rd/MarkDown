use markdown::file::File;

/// Whatever is in a file, opening and saving it must give the same bytes.
#[test]
fn saving_without_editing_changes_nothing() {
    let folder = std::env::temp_dir().join(format!("markdown-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("file.md");
    let samples = ["", "a", "a\n", "a\r\nb\r\n", "a\r\nb\n", "\u{FEFF}a\r\n", "\r", "é\n\n\n", "a\rb\r\n"];
    for sample in samples {
        std::fs::write(&path, sample).unwrap();
        let (file, text) = File::open(&path).unwrap();
        file.save(&path, &text).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), sample.as_bytes(), "{sample:?}");
    }
    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(File::open(&path).is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "no temporary files left");
    std::fs::remove_dir_all(&folder).unwrap();
}
