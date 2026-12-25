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

pub const SAMPLE_RATE: u32 = 44_100;
/// Samples in one buffer for Windows, about one 120 Hz tick of the Sound CPU (~8.33ms).
#[cfg(windows)]
const BUFFER_SAMPLES: usize = (SAMPLE_RATE as usize) / 120;
#[cfg(windows)]
const NUM_BUFFERS: usize = 6; // 6 * 8.33ms = ~50ms ring buffer lookahead
const WSG_CLOCK: u64 = 96_000; // 18.432 MHz / 6 / 32

/// How many samples to hold the next tick's registers for, with `waiting` ticks
/// queued. A tick is 367.5 samples, but the game's clock and the sound card's
/// never quite agree. Holding notes a little longer when the queue is empty and
/// a little shorter when it is long keeps the two together, so ticks are neither
/// repeated nor dropped and sound catches up soon after a stall. Pitch doesn't
/// change.
fn tick_samples(waiting: usize, odd: bool) -> usize {
    match waiting {
        0 | 1 => 371,
        2..=4 => 367 + usize::from(odd),
        _ => 350,
    }
}

struct SharedWsgState {
    tick_queue: VecDeque<[u8; 32]>,
    last_regs: [u8; 32],
    wavetable: [[u8; 32]; 8],
    active: bool,
    /// Loudness from 0 to 10.
    volume: i32,
    paused: bool,
}

/// Turns the queued register ticks into sound, however many samples at a time
/// the sound system asks for.
pub struct Synth {
    state: Arc<Mutex<SharedWsgState>>,
    phase: [u32; 3],
    regs: [u8; 32],
    wavetable: [[u8; 32]; 8],
    volume: i32,
    /// Samples left of the current tick.
    left: usize,
    /// Every other tick is a sample longer.
    odd: bool,
}

impl Synth {
    fn new(state: Arc<Mutex<SharedWsgState>>) -> Self {
        Self { state, phase: [0; 3], regs: [0; 32], wavetable: [[8; 32]; 8], volume: 0, left: 0, odd: false }
    }

    fn next_tick(&mut self) {
        self.odd = !self.odd;
        self.left = tick_samples(0, self.odd);
        let Ok(mut guard) = self.state.lock() else {
            self.volume = 0;
            return;
        };
        self.left = tick_samples(guard.tick_queue.len(), self.odd);
        self.regs = guard.tick_queue.pop_front().unwrap_or(guard.last_regs);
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
        let r = &self.regs;
        let nibbles = |from: usize, to: usize, shift: u32| -> u32 {
            (from..=to).enumerate().map(|(i, at)| (u32::from(r[at]) & 0x0F) << (shift + 4 * i as u32)).sum()
        };
        // Only the first voice has the lowest four bits of pitch.
        let freqs = [nibbles(0x10, 0x14, 0), nibbles(0x16, 0x19, 4), nibbles(0x1B, 0x1E, 4)];
        let waves = [0x05, 0x0A, 0x0F].map(|at: usize| usize::from(r[at] & 0x07));
        let vols = [0x15, 0x1A, 0x1F].map(|at: usize| i32::from(r[at] & 0x0F));
        let steps_fp8 = freqs.map(|f| ((u64::from(f) * WSG_CLOCK * 256) / u64::from(SAMPLE_RATE)) as u32);
        let areas = waves.map(|w| wave_areas(&self.wavetable[w]));
        for sample_out in buf.iter_mut() {
            let mut mix = 0.0;
            for ch in 0..3 {
                if vols[ch] > 0 && steps_fp8[ch] > 0 {
                    let (wave, from) = (&self.wavetable[waves[ch]], self.phase[ch]);
                    let to = u64::from(from) + u64::from(steps_fp8[ch]);
                    let area = area_to(wave, &areas[ch], to) - area_to(wave, &areas[ch], from.into());
                    mix += area as f32 / steps_fp8[ch] as f32 * vols[ch] as f32;
                    self.phase[ch] = (to & 0x0FFF_FFFF) as u32;
                }
            }
            *sample_out = (mix * 4.5 * self.volume as f32) as i16;
        }
    }
}

/// The area under a waveform up to each of its 32 steps, and under all of it.
fn wave_areas(wave: &[u8; 32]) -> [i64; 33] {
    let mut areas = [0; 33];
    for (i, w) in wave.iter().enumerate() {
        areas[i + 1] = areas[i] + ((i64::from(*w) - 8) << 23);
    }
    areas
}

/// The area under the repeating waveform from 0 to `phase`. Dividing what lies
/// between two samples by the distance gives the waveform's average there. Taking
/// just its value at each sample adds false tones, as the steps are sharper than
/// 44.1 kHz can hold.
fn area_to(wave: &[u8; 32], areas: &[i64; 33], phase: u64) -> i64 {
    let step = ((phase >> 23) & 0x1F) as usize;
    let into = (phase & 0x7F_FFFF) as i64;
    (phase >> 28) as i64 * areas[32] + areas[step] + (i64::from(wave[step]) - 8) * into
}

pub struct NamcoWsgAudio {
    state: Arc<Mutex<SharedWsgState>>,
    running: Arc<AtomicBool>,
}

impl NamcoWsgAudio {
    /// Spawns a dedicated 120 Hz Namco WSG hardware synthesizer thread.
    /// Consumes both 120 Hz Sound CPU NMI register ticks per 60 Hz video frame and keeps
    /// 6 `waveOut` buffers continuously queued so audio never underruns or drops half-frame notes.
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(SharedWsgState {
            tick_queue: VecDeque::with_capacity(12),
            last_regs: [0u8; 32],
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

            let mut buffers: Vec<Box<[i16; BUFFER_SAMPLES]>> =
                Vec::with_capacity(NUM_BUFFERS);
            let mut headers: Vec<Box<WAVEHDR>> = Vec::with_capacity(NUM_BUFFERS);

            for _ in 0..NUM_BUFFERS {
                let mut buf = Box::new([0i16; BUFFER_SAMPLES]);
                let mut hdr: Box<WAVEHDR> = Box::new(unsafe { zeroed() });
                hdr.lpData = buf.as_mut_ptr() as *mut u8;
                hdr.dwBufferLength =
                    (BUFFER_SAMPLES * std::mem::size_of::<i16>()) as u32;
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

        Self { state, running }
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
        sound_regs_tick0: &[u8; 32],
        sound_regs_tick1: &[u8; 32],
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
            guard.tick_queue.push_back(*sound_regs_tick0);
            guard.tick_queue.push_back(*sound_regs_tick1);
            guard.last_regs = *sound_regs_tick1;
        }
    }
}

impl Drop for NamcoWsgAudio {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A few ticks of a steady tone on all three voices.
    fn tone() -> NamcoWsgAudio {
        let state = SharedWsgState {
            tick_queue: VecDeque::new(),
            last_regs: [0; 32],
            wavetable: [[8; 32]; 8],
            active: false,
            volume: 10,
            paused: false,
        };
        let running = Arc::new(AtomicBool::new(true));
        let mut audio = NamcoWsgAudio { state: Arc::new(Mutex::new(state)), running };
        let mut regs = [0u8; 32];
        for at in [0x12, 0x17, 0x1D, 0x15, 0x1A, 0x1F] {
            regs[at] = 9;
        }
        let wave: [u8; 32] = std::array::from_fn(|i| if i < 16 { 15 } else { 0 });
        audio.push_frame(&regs, &regs, &[wave; 8]);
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

    /// Plays `seconds` of a game ticking `hz` times a second to a sound card that
    /// takes `buffer` samples at a time, freezing the game for the first
    /// `stall` ticks. Returns the ticks still waiting after each buffer, and how
    /// many times a tick was repeated for want of a new one.
    fn play_against_a_sound_card(hz: f64, buffer: usize, stall: f64, seconds: f64) -> (Vec<usize>, usize) {
        let mut audio = tone();
        let mut synth = audio.synth();
        let mut out = vec![0i16; buffer];
        let (mut ticks, mut waiting, mut repeats) = (0.0, vec![], 0);
        for n in 1.. {
            let now = (n * buffer) as f64 / f64::from(SAMPLE_RATE);
            if now > seconds {
                break;
            }
            while ticks < now * hz && now * hz >= stall {
                ticks += 1.0;
                audio.push_frame(&[0; 32], &[0; 32], &[[8; 32]; 8]);
            }
            let mut rest = &mut out[..];
            while !rest.is_empty() {
                if synth.left == 0 && audio.state.lock().unwrap().tick_queue.is_empty() {
                    repeats += 1;
                }
                let one_tick = synth.left.clamp(1, rest.len());
                let (now, later) = rest.split_at_mut(one_tick);
                synth.fill(now);
                rest = later;
            }
            waiting.push(audio.state.lock().unwrap().tick_queue.len());
        }
        (waiting, repeats)
    }

    #[test]
    fn sound_keeps_step_with_the_game_without_repeating_or_dropping_ticks() {
        // Windows' buffers, then a phone's. Arcade boards ran at 60.6 Hz.
        for buffer in [367, 512, 1024] {
            for hz in [59.9, 60.0, 60.606] {
                let (waiting, repeats) = play_against_a_sound_card(hz, buffer, 0.0, 60.0);
                assert!(repeats <= 8, "{hz} Hz, {buffer}: {repeats} repeats in a minute");
                assert!(waiting.iter().all(|w| *w < 8), "{hz} Hz, {buffer}: queue filled up");
            }
        }
    }

    #[test]
    fn sound_catches_up_within_a_second_of_a_stall() {
        let (waiting, _) = play_against_a_sound_card(60.0, 367, 4.0, 3.0);
        assert!(waiting.iter().max() > Some(&5));
        assert!(waiting[120..].iter().all(|w| *w <= 4), "{:?}", &waiting[120..]);
    }

    /// How loud the tone at `hz` is in `sound`.
    fn loudness(sound: &[i16], hz: f64) -> f64 {
        let turn = std::f64::consts::TAU * hz / f64::from(SAMPLE_RATE);
        let (mut x, mut y) = (0.0, 0.0);
        for (i, s) in sound.iter().enumerate() {
            let fade = 1.0 - (std::f64::consts::TAU * i as f64 / sound.len() as f64).cos();
            x += f64::from(*s) * fade * (turn * i as f64).cos();
            y += f64::from(*s) * fade * (turn * i as f64).sin();
        }
        x.hypot(y) / sound.len() as f64
    }

    #[test]
    fn high_notes_keep_their_pitch_and_gain_few_false_tones() {
        let mut audio = tone();
        let mut regs = [0u8; 32];
        // The first voice alone, at 0x5000 * 96,000 / 2^20 = 1,875 Hz.
        (regs[0x13], regs[0x15]) = (5, 15);
        let wave: [u8; 32] = std::array::from_fn(|i| if i < 16 { 15 } else { 0 });
        audio.state.lock().unwrap().tick_queue.clear();
        audio.push_frame(&regs, &regs, &[wave; 8]);
        let mut sound = vec![0i16; SAMPLE_RATE as usize];
        audio.synth().fill(&mut sound);
        let note = loudness(&sound, 1875.0);
        assert!((3000.0..3400.0).contains(&note), "{note}");
        // The 13th harmonic is past 44.1 kHz's limit and folds back to here,
        // at a 13th of the note's loudness when the waveform isn't averaged.
        let false_tone = loudness(&sound, 44_100.0 - 13.0 * 1875.0);
        assert!(false_tone < note / 13.0 * 0.6, "{false_tone} beside {note}");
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
