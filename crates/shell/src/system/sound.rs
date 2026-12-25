//! The volume of the output and of every program, and the outputs themselves.

use crate::counts::Woke;
use crate::courier::{Courier, Reader, Teller};
use crate::text::{taken, wide};
use crate::windows::Process;
use crate::{Event, Sink, Trouble};
use std::path::PathBuf;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, STGM_READ};
use windows::core::{
    BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement, interface,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgramSound {
    /// Names the source for a wish.
    pub id: String,
    /// None for the sounds of Windows itself.
    pub path: Option<PathBuf>,
    pub process: u32,
    /// The name the program gave to its sound, often empty.
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    /// Something can be heard right now.
    pub sounding: bool,
}

/// Volumes go from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundState {
    /// The id of the output in use, None without any.
    pub output: Option<String>,
    pub outputs: Vec<Output>,
    pub volume: f32,
    pub muted: bool,
    pub programs: Vec<ProgramSound>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SoundWish {
    Volume(f32),
    Mute(bool),
    ProgramVolume {
        id: String,
        volume: f32,
    },
    ProgramMute {
        id: String,
        muted: bool,
    },
    /// Makes this output the usual one. Windows has no public function for it, so this uses the one its own
    /// settings call.
    Output(String),
}

pub(crate) enum News {
    /// Outputs came, went, or another one is the usual one now.
    Outputs,
    /// A program made its first sound.
    Program,
    Level,
    Wish(SoundWish),
}

pub struct Sound(Courier<News>);

impl Sound {
    pub(crate) fn start(sink: Sink, trouble: Trouble) -> std::io::Result<Sound> {
        Courier::start("sound", |teller| Mixer::new(sink, teller), trouble).map(Sound)
    }

    pub fn wish(&self, wish: SoundWish) {
        self.0.tell(News::Wish(wish));
    }
}

struct Mixer {
    sink: Sink,
    teller: Teller<News>,
    devices: IMMDeviceEnumerator,
    listener: IMMNotificationClient,
    outputs: Vec<Output>,
    channel: Option<Channel>,
    state: Option<SoundState>,
}

impl Mixer {
    fn new(sink: Sink, teller: Teller<News>) -> Result<Mixer> {
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }?;
        let listener: IMMNotificationClient = Ear(teller.clone()).into();
        unsafe { devices.RegisterEndpointNotificationCallback(&listener) }?;
        teller.tell(News::Outputs);
        Ok(Mixer {
            sink,
            teller,
            devices,
            listener,
            outputs: Vec::new(),
            channel: None,
            state: None,
        })
    }

    fn follow_outputs(&mut self) -> Result<()> {
        self.channel = None;
        unsafe {
            let all = self
                .devices
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let output = |index| {
                let device = all.Item(index).ok()?;
                Some(Output {
                    id: taken(device.GetId().ok()?)?,
                    name: name_of(&device).unwrap_or_default(),
                })
            };
            self.outputs = (0..all.GetCount()?).filter_map(output).collect();
            let usual = self.devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            self.channel = Some(Channel::new(&usual, &self.teller)?);
        }
        Ok(())
    }

    fn state(&self) -> SoundState {
        let outputs = self.outputs.clone();
        let Some(channel) = &self.channel else {
            return SoundState {
                outputs,
                ..Default::default()
            };
        };
        unsafe {
            SoundState {
                output: Some(channel.id.clone()),
                outputs,
                volume: channel
                    .volume
                    .GetMasterVolumeLevelScalar()
                    .unwrap_or_default(),
                muted: channel.volume.GetMute().is_ok_and(|muted| muted.as_bool()),
                programs: channel
                    .programs
                    .iter()
                    .filter_map(|program| program.state().ok())
                    .collect(),
            }
        }
    }

    fn carry_out(&self, wish: SoundWish) -> Result<()> {
        if let SoundWish::Output(id) = wish {
            return use_output(&id);
        }
        let Some(channel) = &self.channel else {
            return Ok(());
        };
        let program = |id: &str| channel.programs.iter().find(|program| program.id == id);
        let nobody = std::ptr::null();
        unsafe {
            match wish {
                SoundWish::Volume(volume) => channel
                    .volume
                    .SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), nobody),
                SoundWish::Mute(muted) => channel.volume.SetMute(muted, nobody),
                SoundWish::ProgramVolume { id, volume } => program(&id).map_or(Ok(()), |program| {
                    program
                        .level
                        .SetMasterVolume(volume.clamp(0.0, 1.0), nobody)
                }),
                SoundWish::ProgramMute { id, muted } => {
                    program(&id).map_or(Ok(()), |program| program.level.SetMute(muted, nobody))
                }
                SoundWish::Output(_) => Ok(()),
            }
        }
    }
}

impl Reader for Mixer {
    type News = News;
    const KIND: Woke = Woke::Sound;

    fn read(&mut self, news: Vec<News>) {
        if news.iter().any(|news| matches!(news, News::Outputs)) && self.follow_outputs().is_err() {
            self.channel = None;
        }
        if news.iter().any(|news| matches!(news, News::Program))
            && let Some(channel) = &mut self.channel
        {
            let _ = channel.follow_programs(&self.teller);
        }
        for news in news {
            if let News::Wish(wish) = news {
                let _ = self.carry_out(wish);
            }
        }
        let state = self.state();
        if self.state.as_ref() != Some(&state) {
            self.state = Some(state.clone());
            (self.sink)(Event::Sound(state));
        }
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        self.channel = None;
        let _ = unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.listener)
        };
    }
}

fn name_of(device: &IMMDevice) -> Result<String> {
    unsafe {
        let value = device
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_Device_FriendlyName)?;
        Ok(taken(PropVariantToStringAlloc(&value)?).unwrap_or_default())
    }
}

/// The output in use with everything that sounds through it.
struct Channel {
    id: String,
    volume: IAudioEndpointVolume,
    sessions: IAudioSessionManager2,
    listener: IAudioEndpointVolumeCallback,
    newcomers: IAudioSessionNotification,
    programs: Vec<Voice>,
}

impl Channel {
    fn new(device: &IMMDevice, teller: &Teller<News>) -> Result<Channel> {
        unsafe {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let sessions: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let listener: IAudioEndpointVolumeCallback = Ear(teller.clone()).into();
            let newcomers: IAudioSessionNotification = Ear(teller.clone()).into();
            volume.RegisterControlChangeNotify(&listener)?;
            sessions.RegisterSessionNotification(&newcomers)?;
            let id = taken(device.GetId()?).unwrap_or_default();
            let mut channel = Channel {
                id,
                volume,
                sessions,
                listener,
                newcomers,
                programs: Vec::new(),
            };
            channel.follow_programs(teller)?;
            Ok(channel)
        }
    }

    fn follow_programs(&mut self, teller: &Teller<News>) -> Result<()> {
        self.programs.clear();
        unsafe {
            let all = self.sessions.GetSessionEnumerator()?;
            for index in 0..all.GetCount()? {
                if let Ok(voice) = all
                    .GetSession(index)
                    .and_then(|session| Voice::new(session, teller))
                {
                    self.programs.push(voice);
                }
            }
        }
        Ok(())
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        unsafe {
            let _ = self.volume.UnregisterControlChangeNotify(&self.listener);
            let _ = self.sessions.UnregisterSessionNotification(&self.newcomers);
        }
    }
}

/// The sound of one program.
struct Voice {
    id: String,
    process: u32,
    path: Option<PathBuf>,
    control: IAudioSessionControl2,
    level: ISimpleAudioVolume,
    listener: IAudioSessionEvents,
}

impl Voice {
    fn new(session: IAudioSessionControl, teller: &Teller<News>) -> Result<Voice> {
        unsafe {
            let control: IAudioSessionControl2 = session.cast()?;
            let of_windows = control.IsSystemSoundsSession() == S_OK;
            let process = if of_windows {
                0
            } else {
                control.GetProcessId()?
            };
            let listener: IAudioSessionEvents = Ear(teller.clone()).into();
            control.RegisterAudioSessionNotification(&listener)?;
            Ok(Voice {
                id: taken(control.GetSessionInstanceIdentifier()?).unwrap_or_default(),
                process,
                path: Process::open(process).and_then(|process| process.path()),
                level: session.cast()?,
                control,
                listener,
            })
        }
    }

    fn state(&self) -> Result<ProgramSound> {
        unsafe {
            let state = self.control.GetState()?;
            if state == AudioSessionStateExpired {
                return Err(AUDCLNT_E_DEVICE_INVALIDATED.into());
            }
            let name = taken(self.control.GetDisplayName()?).unwrap_or_default();
            Ok(ProgramSound {
                id: self.id.clone(),
                path: self.path.clone(),
                process: self.process,
                // A name like @%SystemRoot% is only a reference into a library.
                name: if name.starts_with('@') {
                    String::new()
                } else {
                    name
                },
                volume: self.level.GetMasterVolume()?,
                muted: self.level.GetMute()?.as_bool(),
                sounding: state == AudioSessionStateActive,
            })
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        let _ = unsafe {
            self.control
                .UnregisterAudioSessionNotification(&self.listener)
        };
    }
}

/// Hears what Windows calls out about sound. None of these calls may wait, so they only leave a note.
#[implement(
    IMMNotificationClient,
    IAudioEndpointVolumeCallback,
    IAudioSessionNotification,
    IAudioSessionEvents
)]
struct Ear(Teller<News>);

impl Ear_Impl {
    fn note(&self, news: News) -> Result<()> {
        self.0.tell(news);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Ear_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.note(News::Outputs)
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.note(News::Outputs)
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        self.note(News::Outputs)
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.note(News::Outputs)
        } else {
            Ok(())
        }
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        if *key == PKEY_Device_FriendlyName {
            self.note(News::Outputs)
        } else {
            Ok(())
        }
    }
}

impl IAudioEndpointVolumeCallback_Impl for Ear_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.note(News::Level)
    }
}

impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.note(News::Program)
    }
}

impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        self.note(News::Level)
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        self.note(News::Level)
    }

    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.note(News::Level)
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.note(News::Program)
    }
}

const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// The part of the settings of Windows that chooses the output. The first functions are never called and only
/// keep the place of the last one.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn unused_0(&self) -> HRESULT;
    fn unused_1(&self) -> HRESULT;
    fn unused_2(&self) -> HRESULT;
    fn unused_3(&self) -> HRESULT;
    fn unused_4(&self) -> HRESULT;
    fn unused_5(&self) -> HRESULT;
    fn unused_6(&self) -> HRESULT;
    fn unused_7(&self) -> HRESULT;
    fn unused_8(&self) -> HRESULT;
    fn unused_9(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

fn use_output(id: &str) -> Result<()> {
    let id = wide(id);
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .set_default_endpoint(PCWSTR(id.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn the_state_of_the_sound_is_told_at_the_start() {
        let (tell, told) = channel();
        let sink: Sink = Arc::new(move |event| {
            let _ = tell.send(event);
        });
        let _sound = Sound::start(sink, Box::new(|error| panic!("{error}"))).unwrap();
        let Event::Sound(state) = told.recv_timeout(Duration::from_secs(10)).unwrap() else {
            panic!()
        };
        assert!((0.0..=1.0).contains(&state.volume));
        assert!(
            state
                .output
                .is_none_or(|id| state.outputs.iter().any(|output| output.id == id))
        );
        assert!(
            state
                .programs
                .iter()
                .all(|program| (0.0..=1.0).contains(&program.volume))
        );
    }

    #[test]
    fn windows_still_knows_the_function_that_chooses_an_output() {
        let _com = crate::pump::Apartment::many();
        let policy: Result<IPolicyConfig> = unsafe { CoCreateInstance(&POLICY, None, CLSCTX_ALL) };
        assert!(policy.is_ok());
    }

    #[test]
    #[ignore = "sets the volume of the output to the value it has and chooses the output that is in use again"]
    fn wishes_reach_windows() {
        let (tell, told) = channel();
        let sink: Sink = Arc::new(move |event| {
            let _ = tell.send(event);
        });
        let sound = Sound::start(sink, Box::new(|error| panic!("{error}"))).unwrap();
        let Event::Sound(state) = told.recv_timeout(Duration::from_secs(10)).unwrap() else {
            panic!()
        };
        sound.wish(SoundWish::Volume(state.volume));
        if let Some(output) = state.output {
            use_output(&output).unwrap();
        }
    }
}
