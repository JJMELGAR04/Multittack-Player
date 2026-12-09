//! Raw declarations mirroring `engine/include/liveplayer_engine.h`.
//! Keep in sync with the header; bump `ABI_VERSION` together with it.

use std::ffi::{c_char, c_int};

pub const ABI_VERSION: u32 = 9;

#[repr(C)]
pub struct lp_engine {
    _private: [u8; 0],
}

pub type lp_result = c_int;
pub const LP_OK: lp_result = 0;
pub const LP_ERR_INVALID_ARGUMENT: lp_result = 1;
pub const LP_ERR_BUFFER_TOO_SMALL: lp_result = 2;
#[allow(dead_code)] // documented code; reported through the catch-all arm
pub const LP_ERR_INTERNAL: lp_result = 3;
pub const LP_ERR_INVALID_STATE: lp_result = 4;

#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
pub struct lp_transport_state {
    pub play_state: i32,
    pub ended: i32,
    pub stretching: i32,
    pub device_xruns: i32,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub tempo_ratio: f64,
    pub master_gain: f64,
    pub audio_load: f64,
    pub render_load: f64,
    pub underruns: u64,
    pub output_mode: i32,
    pub output_channels: i32,
    pub monitor_gain: f64,
    pub main_limiter_gain: f64,
    pub monitor_limiter_gain: f64,
    pub pending_jump_at: f64,
    pub pending_jump_target: f64,
    pub loop_start: f64,
    pub loop_end: f64,
    pub min_jump_lead_sec: f64,
    pub jumps_done: u64,
    pub transpose: f64,
}

pub type JsonFn = unsafe extern "C" fn(*mut lp_engine, *mut c_char, usize, *mut usize) -> lp_result;

unsafe extern "C" {
    pub fn lp_engine_abi_version() -> u32;
    pub fn lp_engine_version() -> *const c_char;
    pub fn lp_engine_juce_version() -> *const c_char;
    pub fn lp_engine_build_type() -> *const c_char;

    pub fn lp_engine_create() -> *mut lp_engine;
    pub fn lp_engine_destroy(engine: *mut lp_engine);
    pub fn lp_engine_last_error(engine: *const lp_engine) -> *const c_char;

    pub fn lp_engine_ping(engine: *mut lp_engine, value: i64, out_value: *mut i64) -> lp_result;
    pub fn lp_engine_describe_audio_devices(
        engine: *mut lp_engine,
        buffer: *mut c_char,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;

    pub fn lp_engine_open_default_output(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_describe_device(
        engine: *mut lp_engine,
        request_json: *const c_char,
        buffer: *mut c_char,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;
    pub fn lp_engine_set_audio_device(engine: *mut lp_engine, request_json: *const c_char) -> lp_result;
    pub fn lp_engine_set_output_channels(engine: *mut lp_engine, main_first: i32, monitor_first: i32) -> lp_result;
    pub fn lp_engine_test_tone(engine: *mut lp_engine, channel: i32) -> lp_result;
    pub fn lp_engine_show_device_panel(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_schedule_jump(engine: *mut lp_engine, at_sec: f64, target_sec: f64) -> lp_result;
    pub fn lp_engine_cancel_jump(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_set_transpose(engine: *mut lp_engine, semitones: f64) -> lp_result;
    pub fn lp_engine_set_cache(engine: *mut lp_engine, dir: *const c_char, max_mb: i64) -> lp_result;
    pub fn lp_engine_set_economy(engine: *mut lp_engine, on: i32) -> lp_result;
    pub fn lp_engine_set_loop(engine: *mut lp_engine, start_sec: f64, end_sec: f64) -> lp_result;
    pub fn lp_engine_preload_song(engine: *mut lp_engine, request_json: *const c_char) -> lp_result;
    pub fn lp_engine_get_output_info(
        engine: *mut lp_engine,
        buffer: *mut c_char,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;

    pub fn lp_engine_load_song(engine: *mut lp_engine, request_json: *const c_char) -> lp_result;
    pub fn lp_engine_get_song_status(
        engine: *mut lp_engine,
        buffer: *mut c_char,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;
    pub fn lp_engine_get_peaks(
        engine: *mut lp_engine,
        track: i32,
        buffer: *mut u8,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;
    pub fn lp_engine_detect_sections(
        engine: *mut lp_engine,
        bpm: f64,
        downbeat_offset_sec: f64,
        beats_per_bar: i32,
    ) -> lp_result;
    pub fn lp_engine_set_track_route(engine: *mut lp_engine, track: i32, bus: i32, role: i32) -> lp_result;
    pub fn lp_engine_set_track_gain(engine: *mut lp_engine, track: i32, gain: f64) -> lp_result;
    pub fn lp_engine_set_output_mode(engine: *mut lp_engine, mode: i32) -> lp_result;
    pub fn lp_engine_set_monitor_gain(engine: *mut lp_engine, gain: f64) -> lp_result;
    pub fn lp_engine_get_meters(engine: *mut lp_engine, values: *mut f32, capacity: usize, out_count: *mut usize)
    -> lp_result;

    pub fn lp_engine_play(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_pause(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_stop(engine: *mut lp_engine) -> lp_result;
    pub fn lp_engine_seek(engine: *mut lp_engine, position_sec: f64) -> lp_result;
    pub fn lp_engine_set_master_gain(engine: *mut lp_engine, gain: f64) -> lp_result;
    pub fn lp_engine_set_tempo_ratio(engine: *mut lp_engine, ratio: f64) -> lp_result;
    pub fn lp_engine_get_transport(engine: *mut lp_engine, out_state: *mut lp_transport_state) -> lp_result;
}

#[repr(C)]
pub struct lp_audio {
    pub left: *mut f32,
    pub right: *mut f32,
    pub frames: i64,
    pub sample_rate: f64,
}

unsafe extern "C" {
    pub fn lp_decode_file(path_utf8: *const c_char, sample_rate: f64, out: *mut lp_audio, error: *mut c_char, error_capacity: usize) -> lp_result;
    pub fn lp_audio_free(audio: *mut lp_audio);
    pub fn lp_analyze_tempo(
        mono: *const f32,
        frames: i64,
        sample_rate: f64,
        beats_per_bar: i32,
        buffer: *mut c_char,
        capacity: usize,
        out_required: *mut usize,
    ) -> lp_result;
}
