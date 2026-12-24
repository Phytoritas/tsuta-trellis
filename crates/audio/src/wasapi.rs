//! The default sound device of Windows, in shared mode.

use crate::{
    RATE,
    desk::Wake,
    render::{Output, Refusal, Woken},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_NOT_FOUND, HANDLE, PROPERTYKEY, WAIT_EVENT, WAIT_OBJECT_0,
        },
        Media::{Audio::*, KernelStreaming::WAVE_FORMAT_EXTENSIBLE, Multimedia::*},
        System::{Com::*, Threading::*},
    },
    core::{PCWSTR, Result, implement, w},
};

/// Length of the buffer in units of 100 ns. Forty milliseconds outlast a busy moment of the PC.
const BUFFER: i64 = 400_000;
/// A device that asks for nothing for this long is gone.
const PATIENCE: u32 = 2_000;

/// Hears from Windows when the default device changes. Its calls come from another thread.
#[implement(IMMNotificationClient)]
struct Watcher {
    desk: Arc<crate::desk::Desk>,
    changed: Arc<AtomicBool>,
}

impl Watcher {
    fn wake(&self) -> Result<()> {
        self.desk.wake.signal();
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Watcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.wake()
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.wake()
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.wake()
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.changed.store(true, Ordering::Release);
            self.wake()?;
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

struct Watch {
    devices: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

struct Stream {
    client: IAudioClient,
    render: IAudioRenderClient,
    frames: u32,
    channels: usize,
    /// Takes the thread out of the audio class again.
    task: Option<HANDLE>,
}

pub struct Device {
    desk: Arc<crate::desk::Desk>,
    changed: Arc<AtomicBool>,
    watch: Option<Watch>,
    stream: Option<Stream>,
    /// Signalled by the device when it takes more sound.
    room: HANDLE,
    com: bool,
}

/// Memory that COM has allocated for us.
struct Format(*mut WAVEFORMATEX);
impl Drop for Format {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

impl Format {
    /// Rate and channels, if the samples are floating point as the mixer writes them.
    fn floats(&self) -> Option<(u32, usize)> {
        // A format that calls itself extensible is followed by the larger structure.
        let plain = unsafe { self.0.read_unaligned() };
        let float = match plain.wFormatTag as u32 {
            WAVE_FORMAT_IEEE_FLOAT => true,
            WAVE_FORMAT_EXTENSIBLE => {
                let whole = unsafe { self.0.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
                let kind = whole.SubFormat;
                kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
            _ => false,
        };
        (float && plain.wBitsPerSample == 32)
            .then_some((plain.nSamplesPerSec, plain.nChannels as usize))
    }
}

impl Device {
    /// Has to be made on the render thread.
    pub fn new(desk: Arc<crate::desk::Desk>) -> Result<Device> {
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let room = unsafe { CreateEventW(None, false, false, None) }?;
        Ok(Device {
            desk,
            changed: Arc::default(),
            watch: None,
            stream: None,
            room,
            com,
        })
    }

    fn watch(&mut self) -> Result<IMMDeviceEnumerator> {
        if let Some(watch) = &self.watch {
            return Ok(watch.devices.clone());
        }
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IMMNotificationClient = Watcher {
                desk: self.desk.clone(),
                changed: self.changed.clone(),
            }
            .into();
            devices.RegisterEndpointNotificationCallback(&client)?;
            self.watch = Some(Watch {
                devices: devices.clone(),
                client,
            });
            Ok(devices)
        }
    }

    fn connect(&mut self) -> Result<(Stream, u32)> {
        let devices = self.watch()?;
        self.changed.store(false, Ordering::Release);
        unsafe {
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let mix = Format(client.GetMixFormat()?);
            let (rate, channels) = match mix.floats() {
                Some(found) => {
                    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, mix.0, None)?;
                    found
                }
                // Windows converts for the rare driver that mixes in another format.
                None => {
                    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
                    let ours = WAVEFORMATEX {
                        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
                        nChannels: 2,
                        nSamplesPerSec: RATE,
                        nAvgBytesPerSec: RATE * 8,
                        nBlockAlign: 8,
                        wBitsPerSample: 32,
                        cbSize: 0,
                    };
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &ours, None)?;
                    (RATE, 2)
                }
            };
            client.SetEventHandle(self.room)?;
            let frames = client.GetBufferSize()?;
            let render: IAudioRenderClient = client.GetService()?;
            render.GetBuffer(frames)?;
            render.ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
            client.Start()?;
            let mut index = 0;
            let stream = Stream {
                client,
                render,
                frames,
                channels,
                task: AvSetMmThreadCharacteristicsW(w!("Audio"), &mut index).ok(),
            };
            Ok((stream, rate))
        }
    }
}

fn milliseconds(time: Duration) -> u32 {
    // Rounded up, so that a timer has run out when the wait ends.
    (time.as_millis() + 1).min(INFINITE as u128 - 1) as u32
}

impl Output for Device {
    fn open(&mut self) -> std::result::Result<u32, Refusal> {
        match self.connect() {
            Ok((stream, rate)) => {
                self.stream = Some(stream);
                Ok(rate)
            }
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Err(Refusal::Nothing),
            Err(_) => Err(Refusal::Busy),
        }
    }

    fn close(&mut self) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        unsafe {
            // The buffer still holds the end of the last fade.
            for _ in 0..8 {
                if self.changed.load(Ordering::Acquire)
                    || !matches!(stream.client.GetCurrentPadding(), Ok(1..))
                {
                    break;
                }
                WaitForSingleObject(self.room, 20);
            }
            let _ = stream.client.Stop();
            if let Some(task) = stream.task {
                let _ = AvRevertMmThreadCharacteristics(task);
            }
        }
    }

    fn rest(&mut self) {
        self.watch = None;
    }

    fn wait(&mut self, wake: &Wake) -> Woken {
        let handles = [wake.handle(), self.room];
        let woken = unsafe { WaitForMultipleObjects(&handles, false, PATIENCE) };
        const ROOM: WAIT_EVENT = WAIT_EVENT(WAIT_OBJECT_0.0 + 1);
        match woken {
            WAIT_OBJECT_0 if self.changed.load(Ordering::Acquire) => Woken::Lost,
            WAIT_OBJECT_0 => Woken::Called,
            ROOM => Woken::Room,
            _ => Woken::Lost,
        }
    }

    fn pause(&mut self, wake: &Wake, time: Option<Duration>) {
        unsafe { WaitForSingleObject(wake.handle(), time.map_or(INFINITE, milliseconds)) };
    }

    fn fill(&mut self, mix: &mut dyn FnMut(&mut [f32], usize)) -> std::result::Result<(), ()> {
        let Some(stream) = &self.stream else {
            return Err(());
        };
        unsafe {
            let waiting = stream.client.GetCurrentPadding().map_err(drop)?;
            let free = stream.frames.saturating_sub(waiting);
            if free == 0 {
                return Ok(());
            }
            let buffer = stream.render.GetBuffer(free).map_err(drop)?;
            // The device lends this many frames until the buffer is released.
            let samples =
                std::slice::from_raw_parts_mut(buffer.cast(), free as usize * stream.channels);
            mix(samples, stream.channels);
            stream.render.ReleaseBuffer(free, 0).map_err(drop)
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.close();
        self.rest();
        unsafe {
            let _ = CloseHandle(self.room);
            if self.com {
                CoUninitialize();
            }
        }
    }
}
