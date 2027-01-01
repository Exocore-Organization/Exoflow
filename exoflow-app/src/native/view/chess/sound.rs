//! Short mono impacts, generated locally. A single worker owns playback so
//! neither a slow device nor a burst of moves can hold up the board.
use std::sync::{OnceLock, mpsc};

const RATE: usize = 48_000;

pub(super) fn play(capture: bool) {
    static QUEUE: OnceLock<Option<mpsc::SyncSender<bool>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("chess-sound".into())
            .spawn(move || {
                let mut seed = 0x78c9_3a2f;
                for capture in rx {
                    output(&synthesize(capture, &mut seed));
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = queue {
        let _ = tx.try_send(capture);
    }
}

fn synthesize(capture: bool, seed: &mut u32) -> Vec<i16> {
    // Model the table, board and piece as inharmonic resonances. Higher
    // frequencies die out first. A brief noise burst adds the surface contact.
    let mut noise = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        *seed as i32 as f32 / i32::MAX as f32
    };
    let pitch = 1.0 + 0.055 * noise();
    let mut samples = vec![0.0f32; RATE * 128 / 1000];
    let mut impact = |ms: usize, speed: f32, gain: f32| {
        for (i, sample) in samples[ms * RATE / 1000..].iter_mut().enumerate() {
            let t = i as f32 / RATE as f32;
            let phase = t * std::f32::consts::TAU * speed;
            let mode = |hz: f32, damping: f32| (phase * hz).sin() * (-t * damping).exp();
            let wood = 0.20 * mode(287., 57.)
                + 0.34 * mode(704., 104.)
                + 0.27 * mode(1287., 150.)
                + 0.25 * mode(2381., 230.)
                + 0.19 * mode(3712., 375.)
                + 0.33 * noise() * (-t * 585.).exp();
            *sample += gain * wood * (t * 7000.).min(1.);
        }
    };
    // On a capture the two pieces knock together before the heavier landing.
    if capture {
        impact(0, pitch * 1.52, 0.23);
        impact(30, pitch * 0.90, 0.32);
    } else {
        impact(0, pitch, 0.27);
    }
    samples.into_iter().map(|s| (s * 32767.) as i16).collect()
}

#[cfg(target_os = "linux")]
fn output(samples: &[i16]) {
    use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
    type Pcm = *mut c_void;

    // ALSA's default PCM also routes through PipeWire or PulseAudio on
    // desktops configured for them. Keep the library optional on Linux.
    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    // SAFETY: the symbol signatures below match alsa/pcm.h. Resolve every
    // symbol before opening the PCM, and close it before unloading the library.
    unsafe {
        let lib = dlopen(c"libasound.so.2".as_ptr(), 2); // RTLD_NOW
        if lib.is_null() {
            return;
        }
        macro_rules! load {
            ($name:literal, $signature:ty) => {{
                let ptr = dlsym(lib, $name.as_ptr());
                if ptr.is_null() {
                    dlclose(lib);
                    return;
                }
                std::mem::transmute::<*mut c_void, $signature>(ptr)
            }};
        }
        let open = load!(
            c"snd_pcm_open",
            unsafe extern "C" fn(*mut Pcm, *const c_char, i32, i32) -> i32
        );
        let configure = load!(
            c"snd_pcm_set_params",
            unsafe extern "C" fn(Pcm, i32, i32, u32, u32, i32, u32) -> i32
        );
        let write = load!(
            c"snd_pcm_writei",
            unsafe extern "C" fn(Pcm, *const c_void, c_ulong) -> c_long
        );
        let drain = load!(c"snd_pcm_drain", unsafe extern "C" fn(Pcm) -> i32);
        let close = load!(c"snd_pcm_close", unsafe extern "C" fn(Pcm) -> i32);
        let mut pcm = std::ptr::null_mut();
        if open(&mut pcm, c"default".as_ptr(), 0, 0) >= 0 {
            // S16_LE, RW_INTERLEAVED, mono with 30 ms latency.
            if configure(pcm, 2, 3, 1, RATE as u32, 1, 30_000) >= 0 {
                let mut remaining = samples;
                while !remaining.is_empty() {
                    let count = write(pcm, remaining.as_ptr().cast(), remaining.len() as c_ulong);
                    if count <= 0 {
                        break;
                    }
                    remaining = &remaining[count as usize..];
                }
                drain(pcm);
            }
            close(pcm);
        }
        dlclose(lib);
    }
}

#[cfg(any(windows, test))]
fn wave(samples: &[i16]) -> Vec<u8> {
    let size = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + size as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend((RATE as u32).to_le_bytes());
    bytes.extend((RATE as u32 * 2).to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend(size.to_le_bytes());
    bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    bytes
}

#[cfg(windows)]
fn output(samples: &[i16]) {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(sound: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
    }
    let bytes = wave(samples);
    // SAFETY: SND_MEMORY | SND_NODEFAULT. The complete WAV buffer lives
    // through synchronous playback on this worker.
    unsafe {
        PlaySoundW(bytes.as_ptr().cast(), std::ptr::null_mut(), 0x0004 | 0x0002);
    }
}

#[cfg(target_os = "android")]
fn output(samples: &[i16]) {
    use std::{ffi::c_void, ptr::null_mut};
    type Handle = *mut c_void;
    #[link(name = "aaudio")]
    unsafe extern "C" {
        fn AAudio_createStreamBuilder(builder: *mut Handle) -> i32;
        fn AAudioStreamBuilder_setSampleRate(builder: Handle, rate: i32);
        fn AAudioStreamBuilder_setChannelCount(builder: Handle, channels: i32);
        fn AAudioStreamBuilder_setFormat(builder: Handle, format: i32);
        fn AAudioStreamBuilder_setUsage(builder: Handle, usage: i32);
        fn AAudioStreamBuilder_openStream(builder: Handle, stream: *mut Handle) -> i32;
        fn AAudioStreamBuilder_delete(builder: Handle) -> i32;
        fn AAudioStream_requestStart(stream: Handle) -> i32;
        fn AAudioStream_write(
            stream: Handle,
            data: *const c_void,
            frames: i32,
            timeout: i64,
        ) -> i32;
        fn AAudioStream_requestStop(stream: Handle) -> i32;
        fn AAudioStream_waitForStateChange(
            stream: Handle,
            state: i32,
            next: *mut i32,
            timeout: i64,
        ) -> i32;
        fn AAudioStream_close(stream: Handle) -> i32;
    }
    // SAFETY: each handle is used only after successful creation, on this
    // thread, and released exactly once. One frame is one i16 sample.
    unsafe {
        let mut builder = null_mut();
        if AAudio_createStreamBuilder(&mut builder) != 0 {
            return;
        }
        AAudioStreamBuilder_setChannelCount(builder, 1);
        AAudioStreamBuilder_setFormat(builder, 1); // PCM_I16
        AAudioStreamBuilder_setSampleRate(builder, RATE as i32);
        AAudioStreamBuilder_setUsage(builder, 14); // GAME
        let mut stream = null_mut();
        let result = AAudioStreamBuilder_openStream(builder, &mut stream);
        AAudioStreamBuilder_delete(builder);
        if result != 0 {
            return;
        }
        if AAudioStream_requestStart(stream) == 0 {
            AAudioStream_write(
                stream,
                samples.as_ptr().cast(),
                samples.len() as i32,
                500_000_000,
            );
            if AAudioStream_requestStop(stream) == 0 {
                // STOPPING -> STOPPED drains the final buffered frames.
                let mut state = 0;
                AAudioStream_waitForStateChange(stream, 9, &mut state, 300_000_000);
            }
        }
        AAudioStream_close(stream);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
fn output(_: &[i16]) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knocks_vary_decay_and_leave_headroom() {
        let mut seed = 1;
        for capture in [false, true] {
            let first = synthesize(capture, &mut seed);
            for _ in 0..8 {
                let samples = synthesize(capture, &mut seed);
                assert_ne!(samples, first);
                let peak = |s: &[i16]| s.iter().map(|x| x.unsigned_abs()).max().unwrap();
                assert!((2500..16000).contains(&peak(&samples)));
                assert!(peak(&samples[samples.len() - RATE / 100..]) < 32);
                let landing = peak(&samples[RATE * 30 / 1000..]);
                assert_eq!(landing > 2400, capture);
            }
        }
    }

    #[test]
    fn wave_header_matches_mono_pcm_payload() {
        let bytes = wave(&[1, -2]);
        assert_eq!(bytes.len(), 48);
        assert_eq!(&bytes[4..8], &40u32.to_le_bytes());
        assert_eq!(&bytes[24..28], &(RATE as u32).to_le_bytes());
        assert_eq!(&bytes[36..], b"data\x04\0\0\0\x01\0\xfe\xff");
    }
}
