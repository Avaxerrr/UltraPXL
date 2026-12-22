//! Windows system transport controls belong to the viewer window, including
//! during gapless switches and fades between two audio outputs.
use std::sync::Arc;
use windows::{
    Foundation::TypedEventHandler,
    Media::*,
    Storage::Streams::{IRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    Win32::{
        System::WinRT::{BSOS_DEFAULT, CreateRandomAccessStreamOverStream},
        UI::Shell::SHCreateMemStream,
    },
    core::{Result, factory},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
pub const BUTTON: u32 = WM_APP + 37;
// Share the bounded PNG from the cover worker without temporary files or
// re-encoding on the UI thread. Windows takes its own copy of these bytes.
fn thumbnail(bytes: &[u8]) -> Option<RandomAccessStreamReference> {
    // SAFETY: the slice is live for the memory stream constructor and its
    // length is limited by the 512px extraction pipe. Both streams use COM ownership.
    let stream: IRandomAccessStream = unsafe {
        let memory = SHCreateMemStream(Some(bytes))?;
        CreateRandomAccessStreamOverStream(&memory, BSOS_DEFAULT).ok()?
    };
    RandomAccessStreamReference::CreateFromStream(&stream).ok()
}

pub struct Transport {
    art: Option<Arc<Vec<u8>>>,
    controls: SystemMediaTransportControls,
    token: i64,
    status: Option<MediaPlaybackStatus>,
    label: (String, String, String),
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.token);
        let _ = self.controls.SetIsEnabled(false);
    }
}
impl Transport {
    pub fn new(window: usize) -> Result<Self> {
        let factory =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the window is live on the UI thread for this registration.
        let controls: SystemMediaTransportControls =
            unsafe { factory.GetForWindow(HWND(window as _))? };
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsEnabled(true)?;
        let token = controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(e) = args.as_ref() {
                // SAFETY: deliver the button value only. Never access UI state here.
                unsafe {
                    PostMessageW(window as _, BUTTON, e.Button()?.0 as usize, 0);
                }
            }
            Ok(())
        }))?;
        Ok(Self {
            controls,
            token,
            status: None,
            art: None,
            label: Default::default(),
        })
    }
    pub fn update(
        &mut self,
        playing: bool,
        title: &str,
        artist: &str,
        album: &str,
        art: Option<&Arc<Vec<u8>>>,
    ) -> Result<()> {
        let status = if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        if self.status != Some(status) {
            self.controls.SetPlaybackStatus(status)?;
            self.status = Some(status);
        }
        if self.art.as_ref().map(Arc::as_ptr) != art.map(Arc::as_ptr)
            || self.label.0 != title
            || self.label.1 != artist
            || self.label.2 != album
        {
            let display = self.controls.DisplayUpdater()?;
            display.ClearAll()?;
            display.SetType(MediaPlaybackType::Music)?;
            let props = display.MusicProperties()?;
            props.SetTitle(&title.into())?;
            props.SetArtist(&artist.into())?;
            props.SetAlbumTitle(&album.into())?;
            if let Some(image) = art.and_then(|bytes| thumbnail(bytes)) {
                let _ = display.SetThumbnail(&image);
            }
            display.Update()?;
            self.art = art.cloned();
            self.label = (title.into(), artist.into(), album.into());
        }
        Ok(())
    }
}
