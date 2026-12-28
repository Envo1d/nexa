//! The Windows system media transport controls (the media panel next to the
//! volume, the lock screen and the hardware media keys) for one window.

use std::{sync::Arc, time::Duration};

use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    },
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    Win32::{Foundation::HWND, System::WinRT::ISystemMediaTransportControlsInterop},
    core::{HSTRING, Ref, factory},
};

/// What was asked for from outside the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    /// The next file is being opened.
    Changing,
    Playing,
    Paused,
}

/// A picture for the panel, ready to be attached.
pub struct Artwork(RandomAccessStreamReference);

impl Artwork {
    /// Takes an encoded image such as PNG. Blocks until Windows has copied
    /// the bytes, so call it off the UI thread.
    pub fn from_encoded(bytes: &[u8]) -> windows::core::Result<Self> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;

        Ok(Self(RandomAccessStreamReference::CreateFromStream(
            &stream,
        )?))
    }
}

/// One window's entry in the panel. It is hidden until [`Self::show`].
pub struct MediaControls {
    controls: SystemMediaTransportControls,
    button_token: i64,
    seek_token: i64,
}

impl MediaControls {
    /// `hwnd` must be a top-level window of this process. `command` runs on a
    /// Windows thread pool thread.
    pub fn new(
        hwnd: isize,
        command: impl Fn(Command) + Send + Sync + 'static,
    ) -> windows::core::Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: the caller passes the handle of a live window of this process.
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as *mut std::ffi::c_void))? };
        controls.SetIsEnabled(false)?;

        let command = Arc::new(command);
        let pressed = command.clone();
        let button_token = controls.ButtonPressed(&TypedEventHandler::new(
            move |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                if let Some(args) = args.as_ref()
                    && let Some(request) = button_command(args.Button()?)
                {
                    pressed(request);
                }

                Ok(())
            },
        ))?;
        let seek_token = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_, args: Ref<PlaybackPositionChangeRequestedEventArgs>| {
                if let Some(args) = args.as_ref() {
                    let position = args.RequestedPlaybackPosition()?;
                    command(Command::Seek(duration(position)));
                }

                Ok(())
            },
        ))?;

        Ok(Self {
            controls,
            button_token,
            seek_token,
        })
    }

    /// Puts a video in the panel, without a picture until one is attached.
    pub fn show(&self, title: &str, subtitle: Option<&str>) -> windows::core::Result<()> {
        self.controls.SetIsPlayEnabled(true)?;
        self.controls.SetIsPauseEnabled(true)?;

        let updater = self.controls.DisplayUpdater()?;
        updater.ClearAll()?;
        updater.SetType(MediaPlaybackType::Video)?;
        let video = updater.VideoProperties()?;
        video.SetTitle(&HSTRING::from(title))?;
        video.SetSubtitle(&HSTRING::from(subtitle.unwrap_or_default()))?;
        updater.Update()?;

        self.controls.SetIsEnabled(true)
    }

    pub fn set_artwork(&self, artwork: &Artwork) -> windows::core::Result<()> {
        let updater = self.controls.DisplayUpdater()?;
        updater.SetThumbnail(&artwork.0)?;
        updater.Update()
    }

    pub fn set_navigation(&self, previous: bool, next: bool) -> windows::core::Result<()> {
        self.controls.SetIsPreviousEnabled(previous)?;
        self.controls.SetIsNextEnabled(next)
    }

    pub fn set_state(&self, state: PlaybackState) -> windows::core::Result<()> {
        self.controls.SetPlaybackStatus(match state {
            PlaybackState::Changing => MediaPlaybackStatus::Changing,
            PlaybackState::Playing => MediaPlaybackStatus::Playing,
            PlaybackState::Paused => MediaPlaybackStatus::Paused,
        })
    }

    /// Windows moves the position on by itself between reports.
    pub fn set_timeline(
        &self,
        position: Duration,
        length: Duration,
        rate: f64,
    ) -> windows::core::Result<()> {
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetStartTime(time_span(Duration::ZERO))?;
        timeline.SetMinSeekTime(time_span(Duration::ZERO))?;
        timeline.SetPosition(time_span(position.min(length)))?;
        timeline.SetMaxSeekTime(time_span(length))?;
        timeline.SetEndTime(time_span(length))?;
        self.controls.SetPlaybackRate(rate)?;
        self.controls.UpdateTimelineProperties(&timeline)
    }

    /// Takes the entry out of the panel.
    pub fn hide(&self) -> windows::core::Result<()> {
        self.controls
            .SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        self.controls.DisplayUpdater()?.ClearAll()?;
        self.controls.DisplayUpdater()?.Update()?;
        self.controls.SetIsEnabled(false)
    }
}

impl Drop for MediaControls {
    fn drop(&mut self) {
        // The window is going away; nothing is left to tell on failure.
        let _ = self.controls.RemoveButtonPressed(self.button_token);
        let _ = self
            .controls
            .RemovePlaybackPositionChangeRequested(self.seek_token);
        let _ = self.hide();
    }
}

fn button_command(button: SystemMediaTransportControlsButton) -> Option<Command> {
    match button {
        SystemMediaTransportControlsButton::Play => Some(Command::Play),
        SystemMediaTransportControlsButton::Pause => Some(Command::Pause),
        SystemMediaTransportControlsButton::Next => Some(Command::Next),
        SystemMediaTransportControlsButton::Previous => Some(Command::Previous),
        _ => None,
    }
}

/// WinRT counts time in 100-nanosecond ticks.
fn time_span(time: Duration) -> TimeSpan {
    TimeSpan {
        Duration: i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX),
    }
}

fn duration(span: TimeSpan) -> Duration {
    let ticks = u64::try_from(span.Duration).unwrap_or(0);

    Duration::from_nanos(ticks.saturating_mul(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_times_to_ticks_and_back() {
        let time = Duration::from_millis(90_500);

        assert_eq!(time_span(time).Duration, 905_000_000);
        assert_eq!(duration(time_span(time)), time);
        assert_eq!(duration(TimeSpan { Duration: -1 }), Duration::ZERO);
    }
}
