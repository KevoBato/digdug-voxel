use std::collections::VecDeque;
#[cfg(windows)]
use std::mem::zeroed;
#[cfg(windows)]
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows_sys::Win32::Media::Audio::{
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutWrite, HWAVEOUT,
    WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
};

use crate::native::sound::Voice;

pub const SAMPLE_RATE: u32 = 44_100;
const SAMPLES_PER_120HZ_TICK: usize = (SAMPLE_RATE as usize) / 120; // 367 samples in half a tick (~8.33ms)
#[cfg(windows)]
const NUM_BUFFERS: usize = 6; // 6 * 8.33ms = ~50ms ring buffer lookahead
/// Steps through a wave in a second at a pitch of one.
const WAVE_CLOCK: u64 = 96_000;

struct Shared {
    tick_queue: VecDeque<[Voice; 3]>,
    last: [Voice; 3],
    wavetable: [[u8; 32]; 8],
    active: bool,
    /// Loudness from 0 to 10.
    volume: i32,
    paused: bool,
}

/// Turns the queued ticks into sound, however many samples at a time
/// the sound system asks for.
pub struct Synth {
    state: Arc<Mutex<Shared>>,
    phase: [u32; 3],
    voices: [Voice; 3],
    wavetable: [[u8; 32]; 8],
    volume: i32,
    /// Samples left of the current tick.
    left: usize,
}

impl Synth {
    fn new(state: Arc<Mutex<Shared>>) -> Self {
        Self { state, phase: [0; 3], voices: Default::default(), wavetable: [[8; 32]; 8], volume: 0, left: 0 }
    }

    fn next_tick(&mut self) {
        self.left = SAMPLES_PER_120HZ_TICK;
        let Ok(mut guard) = self.state.lock() else {
            self.volume = 0;
            return;
        };
        self.voices = guard.tick_queue.pop_front().unwrap_or(guard.last);
        self.wavetable = guard.wavetable;
        self.volume = if guard.paused || !guard.active { 0 } else { guard.volume };
    }

    /// Fills `out` with the next samples, mono at `SAMPLE_RATE`.
    pub fn fill(&mut self, mut out: &mut [i16]) {
        while !out.is_empty() {
            if self.left == 0 {
                self.next_tick();
            }
            let (now, later) = out.split_at_mut(self.left.min(out.len()));
            self.left -= now.len();
            self.play(now);
            out = later;
        }
    }

    fn play(&mut self, buf: &mut [i16]) {
        if self.volume == 0 {
            buf.fill(0);
            return;
        }
        let freqs = self.voices.map(|v| u32::from(v.pitch) << 4);
        let waves = self.voices.map(|v| usize::from(v.wave & 7));
        let vols = self.voices.map(|v| i32::from(v.volume & 15));
        let steps_fp8 = freqs.map(|f| ((u64::from(f) * WAVE_CLOCK * 256) / u64::from(SAMPLE_RATE)) as u32);
        for sample_out in buf.iter_mut() {
            let mut mix: i32 = 0;
            for ch in 0..3 {
                if vols[ch] > 0 && freqs[ch] > 0 {
                    self.phase[ch] = self.phase[ch].wrapping_add(steps_fp8[ch]) & 0x0FFF_FFFF;
                    let sample_idx = ((self.phase[ch] >> 23) & 0x1F) as usize;
                    let wave_sample = i32::from(self.wavetable[waves[ch]][sample_idx]) - 8;
                    mix += wave_sample * vols[ch];
                }
            }
            *sample_out = (mix * 45 * self.volume / 10).clamp(-32767, 32767) as i16;
        }
    }
}

pub struct Audio {
    state: Arc<Mutex<Shared>>,
    running: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    _player: Option<crate::sdl::Player>,
}

impl Audio {
    /// Starts a thread that plays both halves of each tick, and keeps 6
    /// `waveOut` buffers queued so the sound never stops short.
    /// On Linux, SDL has such a thread and asks for the sound.
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(Shared {
            tick_queue: VecDeque::with_capacity(12),
            last: Default::default(),
            wavetable: [[8u8; 32]; 8],
            active: false,
            volume: 10,
            paused: false,
        }));
        let running = Arc::new(AtomicBool::new(true));

        #[cfg(windows)]
        {
            let mut synth = Synth::new(Arc::clone(&state));
            let running_clone = Arc::clone(&running);

            thread::spawn(move || {
            let mut h_wave_out: HWAVEOUT = null_mut();
            let wfx = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };

            let opened = unsafe {
                waveOutOpen(&mut h_wave_out, WAVE_MAPPER, &wfx, 0, 0, 0) == 0
                    && !h_wave_out.is_null()
            };
            if !opened {
                return;
            }

            let mut buffers: Vec<Box<[i16; SAMPLES_PER_120HZ_TICK]>> =
                Vec::with_capacity(NUM_BUFFERS);
            let mut headers: Vec<Box<WAVEHDR>> = Vec::with_capacity(NUM_BUFFERS);

            for _ in 0..NUM_BUFFERS {
                let mut buf = Box::new([0i16; SAMPLES_PER_120HZ_TICK]);
                let mut hdr: Box<WAVEHDR> = Box::new(unsafe { zeroed() });
                hdr.lpData = buf.as_mut_ptr() as *mut u8;
                hdr.dwBufferLength =
                    (SAMPLES_PER_120HZ_TICK * std::mem::size_of::<i16>()) as u32;
                unsafe {
                    waveOutPrepareHeader(
                        h_wave_out,
                        hdr.as_mut() as *mut WAVEHDR,
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                }
                hdr.dwFlags |= WHDR_DONE;
                buffers.push(buf);
                headers.push(hdr);
            }

            let mut current_buf = 0usize;

            while running_clone.load(Ordering::Relaxed) {
                let hdr = &mut headers[current_buf];
                if (hdr.dwFlags & WHDR_DONE) == 0 {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }

                synth.fill(&mut buffers[current_buf][..]);

                hdr.dwFlags &= !WHDR_DONE;
                unsafe {
                    waveOutWrite(
                        h_wave_out,
                        hdr.as_mut() as *mut WAVEHDR,
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                }
                current_buf = (current_buf + 1) % NUM_BUFFERS;
            }

            unsafe {
                waveOutReset(h_wave_out);
                waveOutClose(h_wave_out);
            }
        });
        }

        #[cfg(target_os = "linux")]
        let _player = match crate::sdl::Player::new(Synth::new(Arc::clone(&state))) {
            Ok(player) => Some(player),
            Err(e) => {
                eprintln!("digdug: no sound: {e}");
                None
            }
        };

        Self {
            state,
            running,
            #[cfg(target_os = "linux")]
            _player,
        }
    }

    /// A synthesizer for this sound, for systems that ask for samples
    /// themselves. Each takes ticks from the same queue, so use only one.
    pub fn synth(&self) -> Synth {
        Synth::new(Arc::clone(&self.state))
    }

    /// Sets the loudness, from 0 to 10, and whether to be silent for now.
    pub fn set_volume(&mut self, volume: u32, paused: bool) {
        if let Ok(mut guard) = self.state.lock() {
            guard.volume = volume.min(10) as i32;
            guard.paused = paused;
        }
    }

    #[inline(always)]
    pub fn push_frame(
        &mut self,
        halves: &[[Voice; 3]; 2],
        wavetable: &[[u8; 32]; 8],
    ) {
        if let Ok(mut guard) = self.state.lock() {
            if !guard.active {
                guard.active = true;
                guard.wavetable = *wavetable;
            }
            if guard.tick_queue.len() >= 8 {
                guard.tick_queue.pop_front();
                guard.tick_queue.pop_front();
            }
            guard.tick_queue.extend(halves);
            guard.last = halves[1];
        }
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A few ticks of a steady tone on all three voices.
    fn tone() -> Audio {
        let state = Shared {
            tick_queue: VecDeque::new(),
            last: Default::default(),
            wavetable: [[8; 32]; 8],
            active: false,
            volume: 10,
            paused: false,
        };
        let running = Arc::new(AtomicBool::new(true));
        let mut audio = Audio {
            state: Arc::new(Mutex::new(state)),
            running,
            #[cfg(target_os = "linux")]
            _player: None,
        };
        let voices = [0x90, 0x90, 0x900].map(|pitch| Voice { pitch, volume: 9, wave: 0 });
        let wave: [u8; 32] = std::array::from_fn(|i| if i < 16 { 15 } else { 0 });
        audio.push_frame(&[voices; 2], &[wave; 8]);
        audio
    }

    #[test]
    fn sound_is_the_same_in_pieces_of_any_size() {
        let mut whole = [0i16; 3000];
        tone().synth().fill(&mut whole);
        assert!(whole.iter().any(|s| *s > 1000) && whole.iter().any(|s| *s < -1000));
        for piece in [1, 256, 367, 1024] {
            let mut parts = [0i16; 3000];
            let mut synth = tone().synth();
            parts.chunks_mut(piece).for_each(|c| synth.fill(c));
            assert_eq!(parts[..], whole[..], "pieces of {piece}");
        }
    }

    #[test]
    fn a_paused_game_is_silent() {
        let mut audio = tone();
        audio.set_volume(10, true);
        let mut out = [1i16; 1000];
        audio.synth().fill(&mut out);
        assert!(out.iter().all(|s| *s == 0));
    }
}
