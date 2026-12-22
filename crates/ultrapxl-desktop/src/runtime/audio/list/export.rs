//! Snapshot the ordered queue before starting the worker. The editor can
//! continue to move and remove entries while a slow volume is writing.
use super::*;

pub fn save(
    window: usize,
    path: PathBuf,
    entries: Arc<Vec<Track>>,
    order: Vec<usize>,
) -> mpsc::Receiver<&'static str> {
    let (tx, rx) = mpsc::channel();
    if std::thread::Builder::new()
        .name("playlist export".into())
        .spawn(move || {
            let result =
                write_playlist(&path, &entries, &order).unwrap_or("Playlist could not be saved");
            let _ = tx.send(result);
            wake(window);
        })
        .is_err()
    {
        wake(window)
    }
    rx
}

fn write_playlist(path: &Path, entries: &[Track], order: &[usize]) -> io::Result<&'static str> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("m3u8") || ext.eq_ignore_ascii_case("m3u"))
    {
        return Ok("Choose a .m3u8 or .m3u file");
    }
    let mut drives = Drives::default();
    let mut data = b"#EXTM3U\n".to_vec();
    let mut count = 0;
    for &index in order {
        let track = &entries[index];
        let Some(name) = track.path.to_str() else {
            continue;
        };
        if name.contains(['\r', '\n']) || drives.resolve(Path::new(""), name).is_none() {
            continue;
        }
        if !track.title.is_empty() {
            writeln!(
                data,
                "#EXTINF:-1,{}",
                track.title.replace(['\r', '\n'], " ")
            )?;
        }
        if !track.artist.is_empty() {
            writeln!(data, "#EXTART:{}", track.artist.replace(['\r', '\n'], " "))?;
        }
        if track.start > 0. {
            writeln!(data, "#EXTVLCOPT:start-time={}", track.start)?;
        }
        if let Some(end) = track.end {
            writeln!(data, "#EXTVLCOPT:stop-time={end}")?;
        }
        writeln!(data, "{name}")?;
        count += 1;
        if count > MAX_TRACKS || data.len() > MAX_BYTES {
            return Ok("Queue too large to save");
        }
    }
    if count == 0 {
        return Ok("No local audio tracks to save");
    }

    // Keep any existing playlist intact on failure and never overwrite a
    // linked file in place. The Save dialog confirms replacement first.
    let id = windows::core::GUID::new()
        .map_err(io::Error::other)?
        .to_u128();
    let tmp = path.with_file_name(format!(".ultrapxl-{id:032x}.tmp"));
    let mut file = fs::File::create_new(&tmp)?;
    let write = file.write_all(&data).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write.and_then(|()| fs::rename(&tmp, path)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(if count == order.len() {
        "Playlist saved"
    } else {
        "Saved local audio tracks only"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_export_reopens_cue_segments_and_duplicates_without_writing_to_songs() {
        let dir = std::env::temp_dir().join(format!(
            "ultrapxl-{:032x}",
            windows::core::GUID::new().unwrap().to_u128()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("playlist.m3u8");
        let audio = dir.join("My song.flac");
        fs::write(&audio, b"original").unwrap();
        fs::write(&path, b"previous playlist").unwrap();
        let tracks = playlist(
            &dir,
            "PERFORMER \"A\"\nFILE \"My song.flac\" WAVE\n TRACK 01 AUDIO\n TITLE \"\u{96e8}\"\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n INDEX 01 01:02:15",
            true,
        );
        assert_eq!(tracks.len(), 2);
        write_playlist(&audio, &tracks, &[0]).unwrap();
        assert_eq!(fs::read(&audio).unwrap(), b"original");
        write_playlist(&path, &tracks, &[]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"previous playlist");
        let rx = save(0, path.clone(), Arc::new(tracks.clone()), vec![1, 0, 1]);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            "Playlist saved"
        );
        assert_eq!(
            playlist(&dir, &text(&path).unwrap(), false),
            [tracks[1].clone(), tracks[0].clone(), tracks[1].clone()]
        );
        fs::remove_file(&audio).unwrap();
        fs::remove_file(&path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn large_playlist_round_trip_retains_last_track_and_labels() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!(
            "{:032x}.m3u8",
            windows::core::GUID::new().unwrap().to_u128()
        ));
        let entries = vec![
            Track {
                title: "Intro".into(),
                ..Track::file(dir.join("song.flac"))
            },
            Track::file(dir.join("last.mp3")),
        ];
        let mut order = vec![0; MAX_TRACKS];
        *order.last_mut().unwrap() = 1;
        let now = Instant::now();
        assert_eq!(
            write_playlist(&path, &entries, &order).unwrap(),
            "Playlist saved"
        );
        let elapsed = now.elapsed();
        let now = Instant::now();
        let (tracks, _) = scan(path.clone(), Default::default());
        let read = now.elapsed();
        fs::remove_file(path).unwrap();
        assert_eq!(tracks.len(), MAX_TRACKS);
        assert_eq!(tracks[0], entries[0]);
        assert_eq!(tracks[MAX_TRACKS - 1], entries[1]);
        eprintln!("{MAX_TRACKS} entries, write {elapsed:?}, reload {read:?}");
    }
    #[test]
    fn excluded_sources_discard_pending_labels_and_times() {
        let dir = std::env::current_dir().unwrap();
        let tracks = playlist(
            &dir,
            "#EXTART:Ignore\n#EXTVLCOPT:start-time=2\nhttps://example.org/not-local.wav\n#EXTVLCOPT:stop-time=NaN\nlocal.wav",
            false,
        );
        assert_eq!(tracks, [Track::file(dir.join("local.wav"))]);
    }
}
