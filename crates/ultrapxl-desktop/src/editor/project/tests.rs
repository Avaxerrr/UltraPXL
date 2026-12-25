use super::*;

pub(super) struct Folder(pub(super) PathBuf);
impl Folder {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "upxl-{:032x}",
            windows::core::GUID::new().unwrap().to_u128()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}

#[test]
fn sibling_project_is_portable_and_can_relink_a_moved_source() {
    let folder = Folder::new();
    let src = folder.0.join("été 雪.flac");
    let path = default_path(&src, Storage::Manual);
    assert_eq!(path, folder.0.join("été 雪.flac.upxl"));
    assert_eq!(path, default_path(&src, Storage::Sidecar));
    fs::write(&src, b"original").unwrap();
    let mut recipe = Recipe::default();
    recipe.edits.artwork = Some(folder.0.join("art.png"));
    recipe.edits.start = 2.5;
    recipe.edits.end = 11.;
    recipe.edits.title = "Été".into();
    recipe.output.format = "flac".into();
    save(&path, &src, Kind::Audio, &recipe).unwrap();
    let json: serde_json::Value = read(&path).unwrap();
    assert_eq!(json["source"], "été 雪.flac");
    assert_eq!(json["recipe"]["edits"]["artwork"], "art.png");
    assert_eq!(load(&path).unwrap().recipe, recipe);
    let moved = folder.0.join("renamed.flac");
    fs::rename(&src, &moved).unwrap();
    let loaded = load(&path).unwrap();
    assert_eq!(loaded.source, src);
    assert_eq!(loaded.kind, Kind::Audio);
    assert!(!loaded.matches(&src));
    assert!(loaded.matches(&moved));
    recipe.edits.start = 4.;
    save(&path, &moved, Kind::Audio, &recipe).unwrap();
    let updated = load(&path).unwrap();
    assert_eq!(updated.source, moved);
    assert_eq!(updated.recipe, recipe);
    assert_eq!(fs::read(&moved).unwrap(), b"original");
}

#[test]
fn project_saves_preserve_sources_aliases_and_unrelated_edits() {
    let dir = Folder::new();
    let src = dir.0.join("clip.mov");
    let path = dir.0.join("version.upxl");
    let alias = dir.0.join("alias.upxl");
    let recipe = Recipe::default();
    fs::write(&src, b"original").unwrap();
    fs::hard_link(&src, &alias).unwrap();
    for invalid in [&src, &alias] {
        assert!(save(invalid, &src, Kind::Video, &recipe).is_err());
        assert_eq!(fs::read(invalid).unwrap(), b"original");
    }
    save(&path, &src, Kind::Video, &recipe).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(save(&path, &src, Kind::Audio, &recipe).is_err());
    let mut invalid = recipe.clone();
    invalid.edits.start = f64::NAN;
    assert!(save(&path, &src, Kind::Video, &invalid).is_err());
    fs::write(&src, b"modified").unwrap();
    assert!(!load(&path).unwrap().matches(&src));
    assert!(save(&path, &src, Kind::Video, &recipe).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, b"unrelated").unwrap();
    assert!(save(&path, &src, Kind::Video, &recipe).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"unrelated");
}

#[test]
fn imported_projects_reject_unsafe_hints_unknown_versions_and_oversized_files() {
    let dir = Folder::new();
    let src = dir.0.join("photo.jpg");
    let path = dir.0.join("saved.upxl");
    fs::write(&src, b"photo").unwrap();
    save(&path, &src, Kind::Photo, &Recipe::default()).unwrap();
    let mut json: serde_json::Value = read(&path).unwrap();
    for source in [
        r"sub\file.jpg",
        r"\\server\shared\file.jpg",
        r"..\file.jpg",
        r"\\?\C:\other.jpg",
        r"C:\media\..\other.jpg",
        r"file.jpg:stream",
        r"CON.jpg",
        "file.upxl",
    ] {
        json["source"] = source.into();
        fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(load(&path).is_err(), "{source}");
    }
    json["source"] = "photo.jpg".into();
    json["version"] = 999.into();
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert!(load(&path).is_err());
    fs::File::create(&path)
        .unwrap()
        .set_len(LIMIT as u64 + 1)
        .unwrap();
    assert!(load(&path).err().unwrap().contains("4 MiB"));
}

#[test]
fn library_files_are_separate_and_sample_both_ends_of_long_media() {
    let dir = Folder::new();
    let src = dir.0.join("long.mkv");
    let mut bytes = vec![9; 345_687];
    fs::write(&src, &bytes).unwrap();
    let library = dir.0.join("Edits");
    fs::create_dir(&library).unwrap();
    let path = library.join("movie.upxl");
    save(&path, &src, Kind::Video, &Recipe::default()).unwrap();
    let loaded = load(&path).unwrap();
    assert_eq!(loaded.source, src);
    assert!(loaded.matches(&src));
    *bytes.last_mut().unwrap() = 1;
    fs::write(&src, bytes).unwrap();
    assert!(!loaded.matches(&src));
}
